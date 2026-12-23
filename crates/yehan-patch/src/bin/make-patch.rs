//! Makes the patches of a release. For developers, see scripts/release.ps1.
//!
//! `make-patch <folder of the new release> <its version> <older release folder>...`
//! writes `yehan_<old>-<new>.patch` into the new folder and prints their descriptions
//! (JSON, for `patches` in build-info.json).

use std::path::{Path, PathBuf};

use yehan_patch::{make, sha256, Files, Patch, INSTALLED, PROGRAM};

/// Tauri's packer writes into the program how it was packed. (Kept out of the library, or
/// 夜函 itself would contain this text once more.)
const NOT_PACKED: &[u8] = b"__TAURI_BUNDLE_TYPE_VAR_UNK";
const BY_NSIS: &[u8] = b"__TAURI_BUNDLE_TYPE_VAR_NSS";

/// The program as the installer puts it down, from the loose one of a release.
fn as_installed(mut program: Vec<u8>) -> Result<Vec<u8>, String> {
    let windows = program.windows(NOT_PACKED.len()).enumerate();
    let marks: Vec<usize> = windows
        .filter_map(|(at, w)| (w == NOT_PACKED).then_some(at))
        .collect();
    let [at] = marks[..] else {
        return Err(format!("expected one mark, found {}", marks.len()));
    };
    program[at..at + BY_NSIS.len()].copy_from_slice(BY_NSIS);
    Ok(program)
}

/// The installed files of a release. In its folder the licence has no extension.
fn read(dir: &Path) -> Result<Files, String> {
    let file = |name: &&str| {
        let loose = if *name == "LICENSE.txt" {
            "LICENSE"
        } else {
            *name
        };
        let path = dir.join(loose);
        let data = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let data = if *name == PROGRAM {
            as_installed(data)?
        } else {
            data
        };
        Ok((name.to_string(), data))
    };
    INSTALLED.iter().map(file).collect()
}

/// The version of an older release; its files must still be the published ones.
fn published(dir: &Path) -> Result<String, String> {
    let path = dir.join("build-info.json");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let info: serde_json::Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    for file in info["files"].as_array().into_iter().flatten() {
        let (name, wanted) = (file["name"].as_str(), file["sha256"].as_str());
        let (Some(name), Some(wanted)) = (name, wanted) else {
            return Err(format!("{}: odd list of files", path.display()));
        };
        let path = dir.join(name);
        let data = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        if sha256(&data) != wanted {
            return Err(format!("{} is not the published file", path.display()));
        }
    }
    let version = info["version"].as_str();
    Ok(version
        .ok_or("build-info.json without a version")?
        .to_owned())
}

fn one(new: &Files, version: &str, old: &Path, out: &Path) -> Result<Patch, String> {
    let from = published(old)?;
    let name = format!("yehan_{from}-{version}.patch");
    let (patch, data) = make(&name, &from, &read(old)?, new)?;
    std::fs::write(out.join(&name), data).map_err(|e| format!("{name}: {e}"))?;
    Ok(patch)
}

fn run() -> Result<String, String> {
    let mut args = std::env::args_os().skip(1);
    let usage = "make-patch <new release folder> <version> <older release folder>...";
    let dir = PathBuf::from(args.next().ok_or(usage)?);
    let version = args
        .next()
        .and_then(|v| v.into_string().ok())
        .ok_or(usage)?;
    let new = read(&dir)?;
    let older: Vec<PathBuf> = args.map(PathBuf::from).collect();
    // Half a minute each, on one core.
    let patches: Result<Vec<Patch>, String> = std::thread::scope(|s| {
        let jobs: Vec<_> = older
            .iter()
            .map(|old| s.spawn(|| one(&new, &version, old, &dir)))
            .collect();
        let done = jobs.into_iter().map(|j| j.join());
        done.map(|r| r.unwrap_or_else(|_| Err("panicked".into())))
            .collect()
    });
    serde_json::to_string(&patches?).map_err(|e| e.to_string())
}

fn main() {
    match run() {
        Ok(json) => println!("{json}"),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_of_the_packer_is_set_once() {
        // The names it is compared with lie right beside it.
        let program = |mark: &str| {
            let text = "__TAURI_BUNDLE_TYPE_VAR_";
            format!("MZ{text}MSI{text}NSS{text}{mark}end").into_bytes()
        };
        assert_eq!(as_installed(program("UNK")), Ok(program("NSS")));
        assert!(as_installed(program("NSS")).is_err());
        assert!(as_installed([program("UNK"), program("UNK")].concat()).is_err());
    }
}
