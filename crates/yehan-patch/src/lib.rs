//! Small updates of 夜函: a patch turns the installed files of one version into those of
//! another. `make-patch` makes them for a release, `build-info.json` describes them, and
//! 夜函 applies them (`src-tauri/src/update.rs`).
//!
//! Everything is compared with SHA-256: the patch before it is used, the old files before
//! they are read, the new ones before anything is replaced. Whoever cannot use a patch
//! takes the whole installer.

#[cfg(not(windows))]
compile_error!("yehan-patch only supports Windows");

mod msdelta;
pub mod swap;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The program among the installed files.
pub const PROGRAM: &str = "yehan.exe";
/// All files the installer puts down, apart from its uninstaller. A patch may touch these
/// and nothing else.
pub const INSTALLED: [&str; 3] = [PROGRAM, "LICENSE.txt", "THIRD-PARTY-NOTICES.md"];
/// Nothing of ours is anywhere near as large.
pub const MAX_FILE: u64 = 300 * 1024 * 1024;

/// One patch, as `build-info.json` lists it under `patches`. The file holds the deltas of
/// `files` one after the other.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Patch {
    /// The version it is for.
    pub from: String,
    pub name: String,
    pub size: u64,
    pub sha256: String,
    pub files: Vec<PatchedFile>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PatchedFile {
    pub name: String,
    /// SHA-256 of the old file; `None`: the delta holds the whole file.
    #[serde(default)]
    pub from: Option<String>,
    /// SHA-256 of the new file.
    pub to: String,
    /// Bytes of the new file.
    pub size: u64,
    /// Bytes of the delta.
    pub delta: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum PatchError {
    #[error("not the described patch")]
    Different,
    #[error("{0} is not the expected file")]
    OtherFile(String),
    #[error("{0} cannot be read: {1}")]
    Unreadable(String, std::io::Error),
    #[error("Windows cannot do it for {0} ({1:?})")]
    Windows(String, Option<u32>),
}

pub fn sha256(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn is_sha256(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

impl Patch {
    /// Does the description make sense? It comes from the network.
    pub fn is_sound(&self) -> bool {
        let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_');
        let named = !self.name.starts_with('.') && self.name.bytes().all(plain);
        let file = |f: &PatchedFile| {
            INSTALLED.contains(&f.name.as_str())
                && f.from.as_deref().is_none_or(is_sha256)
                && is_sha256(&f.to)
                && (1..=MAX_FILE).contains(&f.size)
                && (1..=MAX_FILE).contains(&f.delta)
        };
        let once = |f: &PatchedFile| self.files.iter().filter(|o| o.name == f.name).count() == 1;
        named
            && !self.name.is_empty()
            && is_sha256(&self.sha256)
            && self.files.iter().all(|f| file(f) && once(f))
            && self.files.iter().map(|f| f.delta).sum::<u64>() == self.size
            && self.program().is_some_and(|f| f.from.is_some())
    }

    pub fn program(&self) -> Option<&PatchedFile> {
        self.files.iter().find(|f| f.name == PROGRAM)
    }

    /// The new files. `old` reads an installed file. Nothing is written.
    pub fn apply(
        &self,
        patch: &[u8],
        old: impl Fn(&str) -> std::io::Result<Vec<u8>>,
    ) -> Result<Vec<(String, Vec<u8>)>, PatchError> {
        if !self.is_sound() || patch.len() as u64 != self.size || sha256(patch) != self.sha256 {
            return Err(PatchError::Different);
        }
        let mut rest = patch;
        let mut made = Vec::new();
        for file in &self.files {
            // Adds up to the whole, see `is_sound`.
            let (delta, others) = rest.split_at(file.delta as usize);
            rest = others;
            let source = match &file.from {
                None => Vec::new(),
                Some(wanted) => {
                    let data = old(&file.name)
                        .map_err(|e| PatchError::Unreadable(file.name.clone(), e))?;
                    if sha256(&data) != *wanted {
                        return Err(PatchError::OtherFile(file.name.clone()));
                    }
                    data
                }
            };
            let new = msdelta::apply(&source, delta)
                .map_err(|code| PatchError::Windows(file.name.clone(), code))?;
            if new.len() as u64 != file.size || sha256(&new) != file.to {
                return Err(PatchError::OtherFile(file.name.clone()));
            }
            made.push((file.name.clone(), new));
        }
        Ok(made)
    }
}

/// Files by their installed names.
pub type Files = Vec<(String, Vec<u8>)>;

/// The patch file from the files of one version to those of another, with its description.
/// Slow. Files that stay the same are left out.
pub fn make(name: &str, from: &str, old: &Files, new: &Files) -> Result<(Patch, Vec<u8>), String> {
    let mut data = Vec::new();
    let mut files = Vec::new();
    for (file, target) in new {
        let source = old.iter().find(|(n, _)| n == file).map(|(_, d)| d);
        if source == Some(target) {
            continue;
        }
        // Texts travel whole: they are small, and a player may have changed or removed them.
        let source = source.filter(|_| file == PROGRAM);
        let delta = msdelta::create(source.map_or(&[][..], |d| d), target)
            .map_err(|code| format!("{file}: Windows made no delta ({code:?})"))?;
        files.push(PatchedFile {
            name: file.clone(),
            from: source.map(|d| sha256(d)),
            to: sha256(target),
            size: target.len() as u64,
            delta: delta.len() as u64,
        });
        data.extend(delta);
    }
    let patch = Patch {
        from: from.to_owned(),
        name: name.to_owned(),
        size: data.len() as u64,
        sha256: sha256(&data),
        files,
    };
    if !patch.is_sound() {
        return Err(format!("unusable description: {patch:?}"));
    }
    let made = patch
        .apply(&data, |name| {
            let found = old.iter().find(|(n, _)| n == name);
            found
                .map(|(_, d)| d.clone())
                .ok_or(std::io::ErrorKind::NotFound.into())
        })
        .map_err(|e| e.to_string())?;
    let same = made.iter().all(|m| new.contains(m));
    if !same || made.len() != patch.files.len() {
        return Err("the patch does not lead to the new files".into());
    }
    Ok((patch, data))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Something that does not compress by itself.
    fn noise(seed: u32, len: usize) -> Vec<u8> {
        let mut x = seed;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        };
        (0..len).map(|_| next()).collect()
    }

    fn files(program: &[u8], notices: &str) -> Files {
        vec![
            (PROGRAM.into(), program.to_vec()),
            ("LICENSE.txt".into(), b"GPL".to_vec()),
            ("THIRD-PARTY-NOTICES.md".into(), notices.into()),
        ]
    }

    fn reader(files: &Files) -> impl Fn(&str) -> std::io::Result<Vec<u8>> + '_ {
        |name| {
            let found = files.iter().find(|(n, _)| n == name);
            found
                .map(|(_, d)| d.clone())
                .ok_or(std::io::ErrorKind::NotFound.into())
        }
    }

    #[test]
    fn a_patch_is_small_and_leads_to_the_same_bytes() {
        let old = noise(1, 200_000);
        let mut new = old.clone();
        new.splice(70_000..70_000, noise(2, 500));
        new[150_000] ^= 1;
        let (before, after) = (files(&old, "一"), files(&new, "二"));
        let (patch, data) = make("yehan_1.0.0-1.0.1.patch", "1.0.0", &before, &after).unwrap();
        assert!(data.len() < 5_000, "{} bytes", data.len());
        let names: Vec<_> = patch.files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            [PROGRAM, "THIRD-PARTY-NOTICES.md"],
            "changed ones only"
        );
        // The description survives its trip through build-info.json.
        let text = serde_json::to_string(&patch).unwrap();
        let patch: Patch = serde_json::from_str(&text).unwrap();
        let made = patch.apply(&data, reader(&before)).unwrap();
        assert_eq!(made, [after[0].clone(), after[2].clone()]);

        // A text the player has removed does not matter, another program does.
        let program_only = vec![before[0].clone()];
        assert_eq!(patch.apply(&data, reader(&program_only)).unwrap(), made);
        let other = files(&noise(3, 200_000), "一");
        assert!(matches!(
            patch.apply(&data, reader(&other)),
            Err(PatchError::OtherFile(_))
        ));
        assert!(matches!(
            patch.apply(&data, reader(&vec![])),
            Err(PatchError::Unreadable(..))
        ));
    }

    #[test]
    fn a_damaged_patch_is_not_used() {
        let (old, new) = (noise(1, 20_000), noise(2, 20_000));
        let (before, after) = (files(&old, "x"), files(&new, "x"));
        let (patch, data) = make("a.patch", "1.0.0", &before, &after).unwrap();
        let mut damaged = data.clone();
        damaged[data.len() / 2] ^= 1;
        for bad in [&damaged[..], &data[1..], b""] {
            let made = patch.apply(bad, reader(&before));
            assert!(matches!(made, Err(PatchError::Different)));
        }
        // Even one that is described as it is: Windows or the result gives it away.
        let described = Patch {
            sha256: sha256(&damaged),
            ..patch.clone()
        };
        assert!(described.apply(&damaged, reader(&before)).is_err());
        let mut wrong_goal = patch.clone();
        wrong_goal.files[0].to = sha256(b"x");
        assert!(matches!(
            wrong_goal.apply(&data, reader(&before)),
            Err(PatchError::OtherFile(_))
        ));
    }

    #[test]
    fn odd_descriptions_are_refused() {
        let (before, after) = (files(b"MZ old", "x"), files(b"MZ new", "y"));
        let (patch, _) = make("a.patch", "1.0.0", &before, &after).unwrap();
        assert!(patch.is_sound());
        let refused = |change: &dyn Fn(&mut Patch)| {
            let mut p = patch.clone();
            change(&mut p);
            assert!(!p.is_sound(), "{p:?}");
        };
        refused(&|p| p.name = r"..\a.patch".into());
        refused(&|p| p.name = "..".into());
        refused(&|p| p.name.clear());
        refused(&|p| p.files[1].name = "uninstall.exe".into());
        refused(&|p| p.files[1].name = r"..\LICENSE.txt".into());
        refused(&|p| p.files[1].name = PROGRAM.into());
        refused(&|p| p.files.clear());
        refused(&|p| {
            p.files.remove(0);
            p.size = p.files[0].delta;
        });
        refused(&|p| p.files[0].from = None);
        refused(&|p| p.files[0].to = "00".into());
        refused(&|p| p.files[0].size = MAX_FILE + 1);
        refused(&|p| p.size += 1);
        refused(&|p| p.sha256 = "g".repeat(64));
    }
}
