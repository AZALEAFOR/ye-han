//! Newer versions of 夜函: looks at the project's release pages, Gitee first and GitHub
//! when that does not help, and on request fetches what is needed and checks it. That is a
//! small patch when the release has one for exactly this program, otherwise the installer.
//! `finish.rs` puts patched files in place, `commands::install_from` starts the installer.
//!
//! Only these pages are asked, without anything about the user or this PC. Nothing is
//! downloaded or installed before the user says so.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};
use yehan_channels::http::{Http, Request, WinHttp};
use yehan_core::contract::{ReleaseInfo, UpdatePackage, UpdateStatus};
use yehan_patch::{swap, Patch};

use crate::finish::{started, Started};
use crate::runtime::{now_ms, shared};

pub const EV_UPDATE: &str = "yehan://update";

const CURRENT: &str = env!("CARGO_PKG_VERSION");
/// Both are set once in the workspace's Cargo.toml.
const GITEE: &str = env!("CARGO_PKG_HOMEPAGE");
const GITHUB: &str = env!("CARGO_PKG_REPOSITORY");
/// GitHub drops other letters from file names, so the release uses a plain one.
const INSTALLER: &str = "_x64-setup.exe";
/// Written by scripts/release.ps1: size and checksum of every file of the release.
const MANIFEST: &str = "build-info.json";
/// Not in the way of the start itself.
const FIRST_LOOK: Duration = Duration::from_secs(4);
const NEXT_LOOK: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_NOTES: usize = 2000;

const NO_ANSWER: &str = "连不上发布页，没有查到新版本。可以稍后再试，或自己打开发布页看看。";
const ODD_ANSWER: &str = "发布页的回答看不懂，没有查到新版本。可以自己打开发布页看看。";

// ───────────────────────────── the release pages ─────────────────────────────

#[derive(Clone, Debug, PartialEq)]
struct Source {
    /// Describes the newest release (JSON; the same fields on both sites).
    latest: String,
    /// The newest release's manifest at an address that is not limited: GitHub's API
    /// answers only 60 questions an hour to everyone behind the same connection.
    manifest: Option<String>,
    /// Files are only taken from below this address.
    downloads: String,
    /// For the browser.
    page: String,
}

/// In the order they are asked.
fn sources() -> Vec<Source> {
    // For trying the whole way without publishing anything.
    #[cfg(debug_assertions)]
    if let Ok(list) = std::env::var("YEHAN_RELEASES") {
        let of = |base: &str| Source {
            latest: format!("{base}/latest"),
            manifest: None,
            downloads: format!("{base}/"),
            page: base.to_owned(),
        };
        return list.split(',').map(of).collect();
    }
    let sites = [
        (GITEE, "https://gitee.com/", "https://gitee.com/api/v5"),
        (GITHUB, "https://github.com/", "https://api.github.com"),
    ];
    let of = |(project, site, api): (&str, &str, &str)| {
        let name = project.strip_prefix(site)?;
        Some(Source {
            latest: format!("{api}/repos/{name}/releases/latest"),
            manifest: (project == GITHUB)
                .then(|| format!("{project}/releases/latest/download/{MANIFEST}")),
            downloads: format!("{project}/releases/download/"),
            page: format!("{project}/releases"),
        })
    };
    sites.into_iter().filter_map(of).collect()
}

/// A file of a release.
#[derive(Clone, Debug, PartialEq)]
struct Package {
    url: String,
    size: u64,
    sha256: String,
}

#[derive(Clone, Debug, PartialEq)]
struct Release {
    info: ReleaseInfo,
    installer: Option<Package>,
    /// Only with an installer to fall back on.
    patch: Option<(Package, Patch)>,
    source: Source,
}

impl Release {
    fn new(
        version: [u64; 3],
        notes: String,
        installer: Option<Package>,
        patch: Option<(Package, Patch)>,
        source: &Source,
    ) -> Box<Release> {
        let mut release = Release {
            info: ReleaseInfo {
                version: version.map(|n| n.to_string()).join("."),
                notes,
                size_bytes: 0,
                package: UpdatePackage::Full,
                installable: installer.is_some(),
            },
            patch: patch.filter(|_| installer.is_some()),
            installer,
            source: source.clone(),
        };
        release.describe(UpdatePackage::Full);
        Box::new(release)
    }

    fn describe(&mut self, otherwise: UpdatePackage) {
        let (package, file) = match &self.patch {
            Some((file, _)) => (UpdatePackage::Patch, Some(file)),
            None => (otherwise, self.installer.as_ref()),
        };
        self.info.package = package;
        self.info.size_bytes = file.map_or(0, |f| f.size);
    }

    /// The patch is of no use here.
    fn without_patch(mut self) -> Release {
        if self.patch.take().is_some() {
            self.describe(UpdatePackage::FullInstead);
        }
        self
    }
}

/// This program.
struct Me {
    version: String,
    /// SHA-256 of its file: a patch only fits exactly the one it was made for.
    program: Option<String>,
}

fn me() -> &'static Me {
    static ME: OnceLock<Me> = OnceLock::new();
    ME.get_or_init(|| Me {
        version: CURRENT.to_owned(),
        program: std::env::current_exe()
            .and_then(std::fs::read)
            .map(|data| yehan_patch::sha256(&data))
            .ok(),
    })
}

#[derive(Debug, PartialEq)]
enum Found {
    Newer(Box<Release>),
    /// The newest one is not newer than this program.
    Same,
    /// Nothing is published there.
    Nothing,
}

/// `1.2.3`, with or without a leading `v`. Test versions (`1.2.3-beta`) are not offered.
fn version(text: &str) -> Option<[u64; 3]> {
    let text = text.trim();
    let mut parts = text.strip_prefix('v').unwrap_or(text).split('.');
    let mut next = || {
        let part = parts.next()?;
        let plain = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        plain.then(|| part.parse().ok())?
    };
    let v = [next()?, next()?, next()?];
    parts.next().is_none().then_some(v)
}

fn text(v: &serde_json::Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_owned()
}

/// Address of the file of the release whose name ends like this, if it is where our
/// files are. Gitee also lists archives of the source.
fn file(answer: &serde_json::Value, end: &str, source: &Source) -> Option<(String, String)> {
    let assets = answer["assets"].as_array()?;
    let found = assets.iter().find(|a| text(a, "name").ends_with(end))?;
    let url = text(found, "browser_download_url");
    let ours = url.starts_with(&source.downloads) && !url.contains("..");
    ours.then(|| (text(found, "name"), url))
}

/// The patch of the release that is for this program.
fn patch_for(manifest: &serde_json::Value, me: &Me) -> Option<Patch> {
    let program = me.program.as_ref()?;
    let list = manifest["patches"].as_array()?.iter();
    let mut patches = list.filter_map(|p| serde_json::from_value::<Patch>(p.clone()).ok());
    patches.find(|p| {
        let made_for = p.program().and_then(|f| f.from.as_ref());
        p.from == me.version && made_for == Some(program) && p.is_sound()
    })
}

/// Size and checksum of `name` according to the manifest.
fn described(manifest: &serde_json::Value, name: &str) -> Option<(u64, String)> {
    let files = manifest["files"].as_array()?;
    let file = files.iter().find(|f| text(f, "name") == name)?;
    let size = file["size"].as_u64()?;
    let sha256 = text(file, "sha256").to_lowercase();
    let whole = sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit());
    (whole && (1..=yehan_patch::MAX_FILE).contains(&size)).then_some((size, sha256))
}

/// GitHub wants a name; it gets the program's and nothing else.
fn request(url: &str) -> Request {
    Request::get(url).header("User-Agent", "yehan-launcher")
}

/// `None`: there is no such page.
fn json(url: &str) -> Result<Option<serde_json::Value>, &'static str> {
    let answer = WinHttp
        .send(&request(url).header("Accept", "application/json"))
        .map_err(|e| {
            tracing::info!(target: "yehan::update", "release page not reached: {e}");
            NO_ANSWER
        })?;
    if answer.status == 404 {
        return Ok(None);
    }
    if !answer.ok() {
        tracing::info!(target: "yehan::update", "release page answered {}", answer.status);
        return Err(NO_ANSWER);
    }
    // PowerShell may have written the manifest with a mark at the start.
    let body = answer
        .body
        .strip_prefix(b"\xEF\xBB\xBF")
        .unwrap_or(&answer.body);
    serde_json::from_slice(body)
        .map(Some)
        .map_err(|_| ODD_ANSWER)
}

fn look(source: &Source, me: &Me) -> Result<Found, &'static str> {
    let answer = match json(&source.latest) {
        Ok(Some(answer)) => answer,
        Ok(None) => return Ok(Found::Nothing),
        Err(e) => return look_at_manifest(source, me).ok_or(e),
    };
    // Gitee answers `null` or an empty object for a project without releases.
    if answer.is_null() || answer.as_object().is_some_and(|o| o.is_empty()) {
        return Ok(Found::Nothing);
    }
    let found = version(&text(&answer, "tag_name")).ok_or(ODD_ANSWER)?;
    if Some(found) <= version(&me.version) {
        return Ok(Found::Same);
    }
    let installer = file(&answer, INSTALLER, source);
    // Without a checksum to compare the player had better fetch it from the page.
    let manifest = file(&answer, MANIFEST, source)
        .filter(|_| installer.is_some())
        .and_then(|(_, url)| json(&url).ok().flatten())
        .unwrap_or_default();
    let installer = installer.and_then(|(name, url)| {
        let (size, sha256) = described(&manifest, &name)?;
        Some(Package { url, size, sha256 })
    });
    let patch = patch_for(&manifest, me).and_then(|patch| {
        let (_, url) = file(&answer, &patch.name, source)?;
        Some((packed(url, &patch), patch))
    });
    let notes = text(&answer, "body").replace('\r', "");
    let notes = notes.trim().chars().take(MAX_NOTES).collect();
    Ok(Found::Newer(Release::new(
        found, notes, installer, patch, source,
    )))
}

fn packed(url: String, patch: &Patch) -> Package {
    Package {
        url,
        size: patch.size,
        sha256: patch.sha256.clone(),
    }
}

/// The same from the manifest alone. It has no notes.
fn look_at_manifest(source: &Source, me: &Me) -> Option<Found> {
    let manifest = json(source.manifest.as_ref()?).ok()??;
    let found = version(&text(&manifest, "version"))?;
    if Some(found) <= version(&me.version) {
        return Some(Found::Same);
    }
    let files = manifest["files"].as_array()?;
    let mut names = files.iter().map(|f| text(f, "name"));
    let name = names.find(|n| n.ends_with(INSTALLER) && !n.contains(['/', '\\']))?;
    let (size, sha256) = described(&manifest, &name)?;
    let version = found.map(|n| n.to_string()).join(".");
    let at = |name: &str| format!("{}v{version}/{name}", source.downloads);
    let installer = Package {
        url: at(&name),
        size,
        sha256,
    };
    let patch = patch_for(&manifest, me).map(|p| (packed(at(&p.name), &p), p));
    Some(Found::Newer(Release::new(
        found,
        String::new(),
        Some(installer),
        patch,
        source,
    )))
}

/// The first page with something newer. An error only when no page could tell.
fn look_everywhere(sources: &[Source], me: &Me) -> Result<Option<Release>, &'static str> {
    let (mut told, mut problem) = (false, None);
    for source in sources {
        match look(source, me) {
            Ok(Found::Newer(release)) => return Ok(Some(*release)),
            Ok(Found::Same) => told = true,
            Ok(Found::Nothing) => {}
            Err(e) => problem = problem.or(Some(e)),
        }
    }
    match problem {
        Some(e) if !told => Err(e),
        _ => Ok(None),
    }
}

/// Which file of a release is meant.
type Pick = fn(&Release) -> Option<&Package>;

fn the_patch(release: &Release) -> Option<&Package> {
    release.patch.as_ref().map(|(file, _)| file)
}

fn the_installer(release: &Release) -> Option<&Package> {
    release.installer.as_ref()
}

/// The same file on another page.
fn elsewhere(release: &Release, pick: Pick, sources: &[Source], me: &Me) -> Option<Package> {
    let wanted = pick(release)?;
    let others = sources.iter().filter(|s| **s != release.source);
    others
        .filter_map(|s| match look(s, me) {
            Ok(Found::Newer(r)) => pick(&r).cloned(),
            _ => None,
        })
        .find(|file| file.sha256 == wanted.sha256)
}

// ───────────────────────────── fetching ─────────────────────────────

#[derive(Debug, PartialEq)]
enum FetchError {
    Cancelled,
    Network,
    /// Not the file the release page describes.
    Different,
    Disk,
}

/// Fetch `package` to `path`. `progress` gets the bytes so far; `false` stops.
fn fetch(
    package: &Package,
    path: &Path,
    progress: &mut dyn FnMut(u64) -> bool,
) -> Result<(), FetchError> {
    let disk = |e: std::io::Error| {
        tracing::warn!(target: "yehan::update", "cannot store the download: {e}");
        FetchError::Disk
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(disk)?;
    }
    let part = path.with_extension("part");
    let mut file = std::fs::File::create(&part).map_err(disk)?;
    let (mut hash, mut done, mut stop) = (Sha256::new(), 0u64, None);
    let request = request(&package.url).timeout_ms(30_000);
    let answer = WinHttp.stream(&request, &mut |head, data| {
        done += data.len() as u64;
        hash.update(data);
        stop = if !head.ok() || done > package.size {
            Some(FetchError::Different)
        } else if let Err(e) = file.write_all(data) {
            Some(disk(e))
        } else if !progress(done) {
            Some(FetchError::Cancelled)
        } else {
            None
        };
        stop.is_none()
    });
    let end = match (stop, answer) {
        (Some(e), _) => Err(e),
        (None, Err(e)) => {
            tracing::info!(target: "yehan::update", "download stopped: {e}");
            Err(FetchError::Network)
        }
        (None, Ok(head)) if !head.ok() => Err(FetchError::Different),
        (None, Ok(_)) if done < package.size => Err(FetchError::Network),
        (None, Ok(_)) if format!("{:x}", hash.finalize()) != package.sha256 => {
            Err(FetchError::Different)
        }
        (None, Ok(_)) => file.sync_all().map_err(disk),
    };
    drop(file);
    let end = end.and_then(|()| std::fs::rename(&part, path).map_err(disk));
    if end.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    end
}

/// Make the new files out of the installed ones and put them beside these. Returns their
/// names. Fails wherever a patch is of no use, e.g. in a folder that may not be written.
fn unpack(patch: &Patch, file: &Path) -> Result<Vec<String>, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("no folder")?;
    let data = std::fs::read(file).map_err(|e| e.to_string())?;
    let files = patch
        .apply(&data, |name| std::fs::read(dir.join(name)))
        .map_err(|e| e.to_string())?;
    swap::stage(dir, &files).map_err(|e| format!("not staged: {e}"))?;
    Ok(files.into_iter().map(|(name, _)| name).collect())
}

// ───────────────────────────── state ─────────────────────────────

struct Inner {
    status: UpdateStatus,
    release: Option<Release>,
}

/// What is here now, checked and ready to be used.
pub enum Fetched {
    Installer(PathBuf),
    /// New files beside the installed ones, see `finish::hand_over`.
    Staged {
        version: String,
        files: Vec<String>,
    },
}

pub struct Updates {
    inner: Mutex<Inner>,
    cancel: AtomicBool,
    dir: PathBuf,
}

impl Updates {
    pub fn new(data_dir: &Path) -> Self {
        let status = if sources().is_empty() {
            UpdateStatus::Off
        } else {
            UpdateStatus::Idle
        };
        Updates {
            inner: Mutex::new(Inner {
                status,
                release: None,
            }),
            cancel: AtomicBool::new(false),
            dir: data_dir.join("updates"),
        }
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn status(&self) -> UpdateStatus {
        self.inner().status.clone()
    }
}

fn show(app: &AppHandle, status: UpdateStatus) {
    shared(app).updates.inner().status = status.clone();
    let _ = app.emit(EV_UPDATE, &status);
}

/// Look for a newer version. Blocking. `asked`: by the user, who then hears about failures.
pub fn check(app: &AppHandle, asked: bool) {
    let sources = sources();
    if sources.is_empty() {
        return;
    }
    let before = {
        let state = shared(app);
        let mut inner = state.updates.inner();
        if matches!(
            inner.status,
            UpdateStatus::Checking | UpdateStatus::Downloading { .. }
        ) {
            return;
        }
        std::mem::replace(&mut inner.status, UpdateStatus::Checking)
    };
    show(app, UpdateStatus::Checking);
    let status = match look_everywhere(&sources, me()) {
        Ok(Some(release)) => {
            // What happened to the attempt this run began with is still worth knowing.
            let undone = match started() {
                Started::Undone(u) if u.version == release.info.version => Some(u),
                _ => None,
            };
            let info = release.info.clone();
            tracing::info!(target: "yehan::update", "version {} is out: {}, {:?} of {} bytes", info.version, release.source.page, info.package, info.size_bytes);
            shared(app).updates.inner().release = Some(release);
            UpdateStatus::Available {
                release: info,
                problem: undone.map(|u| u.explained()),
            }
        }
        Ok(None) => UpdateStatus::UpToDate {
            checked_at: now_ms(),
        },
        Err(message) if asked => UpdateStatus::Failed {
            message: message.into(),
        },
        // Nobody asked: what was known stays known.
        Err(_) if matches!(before, UpdateStatus::Available { .. }) => before,
        Err(_) => UpdateStatus::Idle,
    };
    show(app, status);
}

/// Fetch what `pick` means, from another page if need be, and show the progress.
fn get(app: &AppHandle, release: &Release, pick: Pick, path: &Path) -> Result<(), FetchError> {
    let state = shared(app);
    let package = pick(release).ok_or(FetchError::Different)?;
    let downloading = |done_bytes| UpdateStatus::Downloading {
        release: release.info.clone(),
        done_bytes,
    };
    show(app, downloading(0));
    let mut told = Instant::now();
    let mut progress = |done| {
        if told.elapsed() >= Duration::from_millis(150) {
            told = Instant::now();
            show(app, downloading(done));
        }
        !state.updates.cancel.load(Ordering::SeqCst) && !state.exiting()
    };
    let mut fetched = fetch(package, path, &mut progress);
    if matches!(fetched, Err(FetchError::Network | FetchError::Different)) {
        if let Some(other) = elsewhere(release, pick, &sources(), me()) {
            tracing::info!(target: "yehan::update", "trying {} instead", other.url);
            fetched = fetch(&other, path, &mut progress);
        }
    }
    if fetched.is_ok() {
        // So small a download may never have shown any progress.
        show(app, downloading(package.size));
    }
    fetched
}

/// Fetch the version on offer. Blocking. `None`: cancelled or not possible; the status says
/// why. After success it still says downloading: the installation follows.
pub fn download(app: &AppHandle) -> Option<Fetched> {
    let state = shared(app);
    let mut release = {
        let mut inner = state.updates.inner();
        if !matches!(inner.status, UpdateStatus::Available { .. }) {
            return None;
        }
        let release = inner.release.clone().filter(|r| r.info.installable)?;
        inner.status = UpdateStatus::Downloading {
            release: release.info.clone(),
            done_bytes: 0,
        };
        state.updates.cancel.store(false, Ordering::SeqCst);
        release
    };
    let version = release.info.version.clone();
    let at = |end: &str| state.updates.dir.join(format!("yehan_{version}{end}"));

    if let Some((_, patch)) = &release.patch {
        let path = at(".patch");
        let useless = match get(app, &release, the_patch, &path) {
            Ok(()) => match unpack(patch, &path) {
                Ok(files) => return Some(Fetched::Staged { version, files }),
                Err(e) => e,
            },
            Err(e @ (FetchError::Cancelled | FetchError::Network)) => return not_fetched(app, e),
            Err(e) => format!("{e:?}"),
        };
        tracing::warn!(target: "yehan::update", "patch not usable, taking the installer: {useless}");
        release = release.without_patch();
        state.updates.inner().release = Some(release.clone());
    }
    let path = at(INSTALLER);
    match get(app, &release, the_installer, &path) {
        Ok(()) => Some(Fetched::Installer(path)),
        Err(e) => not_fetched(app, e),
    }
}

fn not_fetched(app: &AppHandle, e: FetchError) -> Option<Fetched> {
    tracing::info!(target: "yehan::update", "download: {e:?}");
    let problem = match e {
        FetchError::Cancelled => None,
        FetchError::Network => Some("下载没有完成。可以重试，或打开发布页自己下载。"),
        FetchError::Different => {
            Some("下载到的文件和发布页说的不一样，没有安装。可以重试，或打开发布页看看。")
        }
        FetchError::Disk => Some("安装包没有保存成功，请检查磁盘空间后重试。"),
    };
    offer(app, problem.map(str::to_owned));
    None
}

/// Offer the version again after an attempt that did not end in an installation.
pub fn offer(app: &AppHandle, problem: Option<String>) {
    let release = shared(app).updates.inner().release.clone();
    if let Some(release) = release {
        show(
            app,
            UpdateStatus::Available {
                release: release.info,
                problem,
            },
        );
    }
}

pub fn cancel(app: &AppHandle) {
    shared(app).updates.cancel.store(true, Ordering::SeqCst);
}

/// The page for the browser: where the version on offer is, or the first one.
pub fn page(app: &AppHandle) -> Option<String> {
    let offered = shared(app).updates.inner().release.clone();
    let source = offered
        .map(|r| r.source)
        .or_else(|| sources().into_iter().next());
    source.map(|s| s.page)
}

/// Looks after the start and then once a day, unless the user turned that off.
pub fn start(app: AppHandle) {
    let spawned = std::thread::Builder::new()
        .name("yehan-update".into())
        .spawn(move || {
            crate::finish::tidy();
            // Downloads of earlier updates have done their work.
            let _ = std::fs::remove_dir_all(&shared(&app).updates.dir);
            std::thread::sleep(FIRST_LOOK);
            while !shared(&app).exiting() {
                let wanted = shared(&app).core().settings.update_check;
                if wanted {
                    check(&app, false);
                }
                std::thread::sleep(NEXT_LOOK);
            }
        });
    if let Err(e) = spawned {
        tracing::error!(target: "yehan::update", "update thread failed: {e}");
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    use serde_json::json;

    use super::*;

    #[test]
    fn versions_are_compared_as_numbers() {
        assert_eq!(version("v0.10.2"), Some([0, 10, 2]));
        assert!(version("0.10.0") > version("v0.9.9"));
        for odd in [
            "",
            "1.2",
            "1.2.3.4",
            "1.2.3-beta",
            "1.2.x",
            "v1..3",
            "+1.2.3",
        ] {
            assert_eq!(version(odd), None, "{odd}");
        }
        assert!(
            version(CURRENT).is_some(),
            "our own version can be compared"
        );
    }

    type Pages = Vec<(&'static str, &'static str, Vec<u8>)>;

    /// A release page on this PC: path, status and body of each answer. Other paths get 404.
    fn site(pages: impl FnOnce(&str) -> Pages) -> Source {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let pages = pages(&base);
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let first = lines.next().and_then(Result::ok).unwrap_or_default();
                while lines
                    .next()
                    .and_then(Result::ok)
                    .is_some_and(|l| !l.is_empty())
                {}
                let path = first.split(' ').nth(1).unwrap_or_default();
                let page = pages.iter().find(|(p, ..)| *p == path);
                let (status, body) = page.map_or(("404 Not Found", &[][..]), |p| (p.1, &p.2));
                // "short": says there is more than it sends.
                let extra = usize::from(status.ends_with("short"));
                let length = body.len() + extra;
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(body);
            }
        });
        Source {
            latest: format!("{base}/latest"),
            manifest: Some(format!("{base}/newest/build-info.json")),
            downloads: format!("{base}/files/"),
            page: base,
        }
    }

    const OK: &str = "200 OK";

    fn at(version: &str) -> Me {
        Me {
            version: version.to_owned(),
            program: Some(yehan_patch::sha256(b"MZ old")),
        }
    }

    fn manifest(content: &[u8]) -> Vec<u8> {
        let file = json!({"name": "yehan_x64-setup.exe", "size": content.len(), "sha256": format!("{:x}", Sha256::digest(content))});
        json!({"version": "1.0.0", "files": [{"name": "LICENSE", "size": 1}, file]})
            .to_string()
            .into_bytes()
    }

    fn latest(base: &str, tag: &str) -> Vec<u8> {
        let asset = |name: &str, at: &str| json!({"name": name, "browser_download_url": format!("{base}{at}{name}")});
        json!({"tag_name": tag, "body": "第一行\r\n第二行\n", "assets": [
            asset("v9.zip", "/archive/"), asset("yehan_x64-setup.exe", "/files/"), asset(MANIFEST, "/files/"),
        ]})
        .to_string()
        .into_bytes()
    }

    /// A complete release whose installer is `content`, announced as `announced`.
    fn release(tag: &'static str, content: &'static [u8], announced: &'static [u8]) -> Source {
        site(|base| {
            vec![
                ("/latest", OK, latest(base, tag)),
                ("/files/build-info.json", OK, manifest(announced)),
                ("/files/yehan_x64-setup.exe", OK, content.to_vec()),
            ]
        })
    }

    fn silent() -> Source {
        let gone = "http://127.0.0.1:9".to_owned();
        Source {
            latest: format!("{gone}/latest"),
            manifest: None,
            downloads: gone.clone(),
            page: gone,
        }
    }

    #[test]
    fn only_a_newer_version_is_offered() {
        let of = |tag| look_everywhere(&[release(tag, b"12345", b"12345")], &at("0.2.0"));
        assert_eq!(of("v0.2.0"), Ok(None));
        assert_eq!(of("v0.1.9"), Ok(None));
        assert_eq!(of("nightly"), Err(ODD_ANSWER));
        let found = of("v0.10.0").unwrap().unwrap();
        let info = &found.info;
        assert_eq!((info.version.as_str(), info.size_bytes), ("0.10.0", 5));
        assert_eq!(info.notes, "第一行\n第二行");
        assert!(info.installable && info.package == UpdatePackage::Full);
        let installer = found.installer.as_ref().unwrap();
        assert!(installer.url.ends_with("/files/yehan_x64-setup.exe"));
    }

    #[test]
    fn the_second_page_helps_when_the_first_cannot() {
        let empty = || site(|_| vec![("/latest", OK, b"null".to_vec())]);
        let missing = || site(|_| vec![]);
        let broken = || site(|_| vec![("/latest", "500 Oops", vec![])]);
        let new = || release("v1.0.0", b"12345", b"12345");
        let old = || release("v0.1.0", b"12345", b"12345");
        let look = |a: Source, b: Source| {
            let second = b.clone();
            look_everywhere(&[a, b], &at("0.2.0")).map(|r| r.map(|r| r.source == second))
        };
        for first in [silent(), empty(), missing(), broken(), old()] {
            assert_eq!(look(first, new()), Ok(Some(true)));
        }
        assert_eq!(
            look(new(), new()),
            Ok(Some(false)),
            "the first one is preferred"
        );
        assert_eq!(look(old(), silent()), Ok(None));
        assert_eq!(look(missing(), empty()), Ok(None));
        assert_eq!(look(missing(), silent()), Err(NO_ANSWER));
        assert_eq!(look(silent(), broken()), Err(NO_ANSWER));
    }

    /// What GitHub does to a busy connection.
    #[test]
    fn the_manifest_is_enough_when_the_api_refuses() {
        let limited = |manifest: Vec<u8>| {
            let refused = b"{}".to_vec();
            site(|_| {
                vec![
                    ("/latest", "403 rate limit exceeded", refused),
                    ("/newest/build-info.json", OK, manifest),
                ]
            })
        };
        let look = |manifest, current| look_everywhere(&[limited(manifest)], &at(current));
        let found = look(manifest(b"12345"), "0.2.0").unwrap().unwrap();
        assert_eq!(
            (found.info.version.as_str(), found.info.size_bytes),
            ("1.0.0", 5)
        );
        assert!(found.info.installable && found.info.notes.is_empty());
        let installer = found.installer.as_ref().unwrap();
        assert!(installer.url.ends_with("/files/v1.0.0/yehan_x64-setup.exe"));
        assert_eq!(look(manifest(b"12345"), "1.0.0"), Ok(None));
        for odd in ["{}", "nothing", r#"{"version":"1.0.0","files":[]}"#] {
            assert_eq!(look(odd.into(), "0.2.0"), Err(NO_ANSWER), "{odd}");
        }
    }

    #[test]
    fn an_unusual_release_is_left_to_the_browser() {
        let installable = |pages: &dyn Fn(&str) -> Pages| {
            let found = look_everywhere(&[site(|base| pages(base))], &at("0.1.0"));
            found.unwrap().unwrap().info.installable
        };
        let no_manifest = |base: &str| vec![("/latest", OK, latest(base, "v1.0.0"))];
        assert!(!installable(&no_manifest));
        let not_listed = |base: &str| {
            let list = br#"{"files":[{"name":"other.exe","size":5,"sha256":"00"}]}"#.to_vec();
            vec![
                ("/latest", OK, latest(base, "v1.0.0")),
                ("/files/build-info.json", OK, list),
            ]
        };
        assert!(!installable(&not_listed));
        // Files that lie somewhere else are not ours.
        let elsewhere = |base: &str| {
            vec![
                ("/latest", OK, latest(&format!("{base}/other"), "v1.0.0")),
                ("/other/files/build-info.json", OK, manifest(b"12345")),
            ]
        };
        assert!(!installable(&elsewhere));
    }

    #[test]
    fn a_file_is_kept_only_when_it_is_the_described_one() {
        let dir = std::env::temp_dir().join(format!("yehan 更新 {}", std::process::id()));
        let run = |source: Source, go_on: bool| {
            let found = look_everywhere(&[source], &at("0.1.0")).unwrap().unwrap();
            let path = dir.join("yehan_9.0.0_x64-setup.exe");
            fetch(&found.installer.unwrap(), &path, &mut |_| go_on).map(|()| path)
        };
        let files = || std::fs::read_dir(&dir).map_or(0, |d| d.count());
        let path = run(release("v9.0.0", b"12345", b"12345"), true).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"12345");
        std::fs::remove_file(path).unwrap();

        let answering = |status: &'static str, content: &'static [u8]| {
            site(|base| {
                vec![
                    ("/latest", OK, latest(base, "v9.0.0")),
                    ("/files/build-info.json", OK, manifest(b"12345")),
                    ("/files/yehan_x64-setup.exe", status, content.to_vec()),
                ]
            })
        };
        let cases = [
            (answering(OK, b"54321"), true, FetchError::Different),
            (answering(OK, b"123456"), true, FetchError::Different),
            (
                answering("404 Not Found", b"12345"),
                true,
                FetchError::Different,
            ),
            (answering("403 Forbidden", b""), true, FetchError::Different),
            (answering(OK, b"123"), true, FetchError::Network),
            (answering("200 short", b"1234"), true, FetchError::Network),
            (answering(OK, b"12345"), false, FetchError::Cancelled),
        ];
        for (i, (source, go_on, wanted)) in cases.into_iter().enumerate() {
            assert_eq!(run(source, go_on), Err(wanted), "case {i}");
            assert_eq!(files(), 0, "case {i} leaves nothing");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn another_page_replaces_only_the_same_file() {
        let first = release("v1.0.0", b"12345", b"12345");
        let found = look_everywhere(std::slice::from_ref(&first), &at("0.1.0"))
            .unwrap()
            .unwrap();
        let same = release("v1.0.0", b"12345", b"12345");
        let changed = release("v1.0.0", b"54321", b"54321");
        let other = |list: &[Source]| {
            elsewhere(&found, the_installer, list, &at("0.1.0")).map(|file| file.url)
        };
        assert_eq!(other(&[first.clone(), changed.clone()]), None);
        let there = format!("{}yehan_x64-setup.exe", same.downloads);
        assert_eq!(
            other(&[first.clone(), silent(), changed, same.clone()]),
            Some(there)
        );
        let patch = elsewhere(&found, the_patch, &[first, same], &at("0.1.0"));
        assert_eq!(patch, None, "there is none");
    }

    /// A release with a patch from 0.9.0, and the patch file.
    fn with_patch(change: impl FnOnce(&mut serde_json::Value)) -> (Vec<u8>, Vec<u8>) {
        let files = |program: &[u8]| vec![(yehan_patch::PROGRAM.to_owned(), program.to_vec())];
        let (old, new) = (files(b"MZ old"), files(b"MZ new"));
        let (patch, data) =
            yehan_patch::make("yehan_0.9.0-1.0.0.patch", "0.9.0", &old, &new).unwrap();
        let mut list: serde_json::Value = serde_json::from_slice(&manifest(b"12345")).unwrap();
        list["patches"] = json!([{"from": "of a later kind"}, patch]);
        change(&mut list["patches"][1]);
        (list.to_string().into_bytes(), data)
    }

    fn latest_with_patch(base: &str) -> Vec<u8> {
        let mut answer: serde_json::Value =
            serde_json::from_slice(&latest(base, "v1.0.0")).unwrap();
        let name = "yehan_0.9.0-1.0.0.patch";
        let asset = json!({"name": name, "browser_download_url": format!("{base}/files/{name}")});
        answer["assets"].as_array_mut().unwrap().push(asset);
        answer.to_string().into_bytes()
    }

    #[test]
    fn a_patch_is_preferred_when_it_is_for_this_program() {
        let (list, data) = with_patch(|_| {});
        let whole = |list: Vec<u8>, data: Vec<u8>| {
            site(|base| {
                vec![
                    ("/latest", OK, latest_with_patch(base)),
                    ("/files/build-info.json", OK, list),
                    ("/files/yehan_0.9.0-1.0.0.patch", OK, data),
                ]
            })
        };
        let look = |source: Source, me: &Me| look_everywhere(&[source], me).unwrap().unwrap();
        let found = look(whole(list.clone(), data.clone()), &at("0.9.0"));
        let size = data.len() as u64;
        assert_eq!(
            (found.info.package, found.info.size_bytes),
            (UpdatePackage::Patch, size)
        );
        let (file, patch) = found.patch.clone().unwrap();
        let path = std::env::temp_dir().join(format!("yehan 补丁 {}", std::process::id()));
        fetch(&file, &path, &mut |_| true).unwrap();
        let made = patch.apply(&std::fs::read(&path).unwrap(), |_| Ok(b"MZ old".to_vec()));
        assert_eq!(made.unwrap()[0].1, b"MZ new");
        std::fs::remove_file(path).unwrap();
        let other = [silent(), whole(list.clone(), data.clone())];
        assert!(elsewhere(&found, the_patch, &other, &at("0.9.0")).is_some());

        // Without it the installer is left.
        let instead = found.without_patch().info;
        assert_eq!(
            (instead.package, instead.size_bytes),
            (UpdatePackage::FullInstead, 5)
        );

        // Another version, a changed or unknown program, an odd description, no such file.
        let changed = Me {
            program: Some(yehan_patch::sha256(b"MZ changed")),
            ..at("0.9.0")
        };
        let unknown = Me {
            program: None,
            ..at("0.9.0")
        };
        let odd = with_patch(|p| p["files"][0]["name"] = json!("other.exe")).0;
        let missing = site(|base| {
            vec![
                ("/latest", OK, latest(base, "v1.0.0")),
                ("/files/build-info.json", OK, list.clone()),
            ]
        });
        let cases = [
            (whole(list.clone(), data.clone()), at("0.8.0")),
            (whole(list.clone(), data.clone()), changed),
            (whole(list.clone(), data.clone()), unknown),
            (whole(odd, data.clone()), at("0.9.0")),
            (missing, at("0.9.0")),
        ];
        for (i, (source, me)) in cases.into_iter().enumerate() {
            let info = look(source, &me).info;
            assert_eq!(
                (info.package, info.size_bytes),
                (UpdatePackage::Full, 5),
                "case {i}"
            );
        }

        // From the manifest alone.
        let limited = site(|_| {
            vec![
                ("/latest", "403 rate limit exceeded", b"{}".to_vec()),
                ("/newest/build-info.json", OK, list),
            ]
        });
        let (file, _) = look(limited, &at("0.9.0")).patch.unwrap();
        assert!(file.url.ends_with("/files/v1.0.0/yehan_0.9.0-1.0.0.patch"));
    }

    /// `yehan_patch::INSTALLED` has to follow what the installer puts down.
    #[test]
    fn patches_know_every_installed_file() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let resources = config["bundle"]["resources"].as_object().unwrap();
        let mut installed: Vec<&str> = resources.values().filter_map(|v| v.as_str()).collect();
        installed.push(yehan_patch::PROGRAM);
        installed.sort();
        let mut known = yehan_patch::INSTALLED.to_vec();
        known.sort();
        assert_eq!(installed, known);
        assert_eq!(config["productName"], "夜函");
        assert_eq!(config["mainBinaryName"], "yehan");
    }

    #[test]
    fn the_release_pages_may_be_opened() {
        for source in sources() {
            assert!(
                yehan_platform::is_allowed_url(&source.page),
                "{}",
                source.page
            );
        }
    }
}
