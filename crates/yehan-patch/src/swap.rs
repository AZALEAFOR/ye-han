//! Exchanging the installed files for new ones, and back.
//!
//! The new files wait beside the old ones as `<name>.new`; the old ones are kept as
//! `<name>.old` until the new version has shown that it works. Windows lets a running
//! program be renamed, but neither overwritten nor deleted. Which of the three exist tells
//! how far an exchange came, so it can be undone at any point.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::{Files, INSTALLED, PROGRAM};

const STEP: Duration = Duration::from_millis(100);

fn new(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.new"))
}

fn old(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.old"))
}

/// Virus scanners hold new files for a moment, ending programs their own one.
fn patiently<T>(patience: Duration, mut act: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let begun = Instant::now();
    loop {
        match act() {
            Err(e) if e.kind() != io::ErrorKind::NotFound && begun.elapsed() < patience => {
                std::thread::sleep(STEP);
            }
            done => return done,
        }
    }
}

fn remove(path: &Path, patience: Duration) -> io::Result<()> {
    match patiently(patience, || std::fs::remove_file(path)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        done => done,
    }
}

/// Put the new files beside the old ones and make sure they arrived.
pub fn stage(dir: &Path, files: &Files) -> io::Result<()> {
    let write = |(name, data): &(String, Vec<u8>)| {
        let path = new(dir, name);
        let mut file = std::fs::File::create(&path)?;
        io::Write::write_all(&mut file, data)?;
        file.sync_all()?;
        drop(file);
        let arrived = patiently(Duration::from_secs(5), || std::fs::read(&path))? == *data;
        arrived
            .then_some(())
            .ok_or(io::ErrorKind::InvalidData.into())
    };
    let staged = files.iter().try_for_each(write);
    if staged.is_err() {
        for (name, _) in files {
            let _ = std::fs::remove_file(new(dir, name));
        }
    }
    staged
}

/// Texts first, the program last: until then everything still is the old version.
fn in_order<'a>(names: &'a [String]) -> impl DoubleEndedIterator<Item = &'a str> {
    let texts = names.iter().filter(|n| *n != PROGRAM);
    let program = names.iter().filter(|n| *n == PROGRAM);
    let all: Vec<&'a str> = texts.chain(program).map(String::as_str).collect();
    all.into_iter()
}

/// Let the staged files take their places. After an error the old ones are back.
pub fn swap(dir: &Path, names: &[String], patience: Duration) -> io::Result<()> {
    for name in names {
        // Of an earlier update.
        remove(&old(dir, name), patience)?;
        std::fs::metadata(new(dir, name))?;
    }
    let exchange = |name: &str| {
        let path = dir.join(name);
        match patiently(patience, || std::fs::rename(&path, old(dir, name))) {
            Err(e) if e.kind() == io::ErrorKind::NotFound && name != PROGRAM => {}
            done => done?,
        }
        patiently(patience, || std::fs::rename(new(dir, name), &path))
    };
    let done = in_order(names).try_for_each(exchange);
    if done.is_err() {
        let _ = restore(dir, names, patience);
    }
    done
}

/// Bring the old files back, however far `swap` came, and drop the new ones.
pub fn restore(dir: &Path, names: &[String], patience: Duration) -> io::Result<()> {
    let mut failed = None;
    // The program first: it matters most.
    for name in in_order(names).rev() {
        let (path, staged, kept) = (dir.join(name), new(dir, name), old(dir, name));
        let back = if kept.exists() {
            patiently(patience, || std::fs::rename(&kept, &path))
        } else if staged.exists() {
            Ok(()) // was not touched
        } else {
            remove(&path, patience) // had no predecessor
        };
        if let Err(e) = back {
            failed = failed.or(Some(e));
        }
        let _ = remove(&staged, Duration::ZERO);
    }
    failed.map_or(Ok(()), Err)
}

/// Is the new file in its place, with the old one still kept?
pub fn is_swapped(dir: &Path, name: &str) -> bool {
    old(dir, name).exists()
}

/// Remove what an update left behind.
pub fn tidy(dir: &Path, patience: Duration) {
    for name in INSTALLED {
        for path in [new(dir, name), old(dir, name)] {
            let _ = remove(&path, patience);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::windows::fs::OpenOptionsExt;

    use super::*;

    const LICENCE: &str = "LICENSE.txt";
    const SOON: Duration = Duration::from_millis(300);

    struct Place(PathBuf);

    impl Place {
        fn new(name: &str, files: &[(&str, &str)]) -> Place {
            let dir = std::env::temp_dir().join(format!("夜函 {name} {}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            for (name, text) in files {
                std::fs::write(dir.join(name), text).unwrap();
            }
            Place(dir)
        }

        /// Name and content of everything in the folder.
        fn all(&self) -> Vec<(String, String)> {
            let list = std::fs::read_dir(&self.0).unwrap().flatten();
            let mut all: Vec<_> = list
                .map(|e| {
                    let text = std::fs::read_to_string(e.path()).unwrap();
                    (e.file_name().into_string().unwrap(), text)
                })
                .collect();
            all.sort();
            all
        }

        fn has(&self, files: &[(&str, &str)]) {
            let own = |(n, t): &(&str, &str)| (n.to_string(), t.to_string());
            let mut wanted: Vec<_> = files.iter().map(own).collect();
            wanted.sort();
            assert_eq!(self.all(), wanted);
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn files(list: &[(&str, &str)]) -> (Files, Vec<String>) {
        let files: Files = list
            .iter()
            .map(|(n, t)| (n.to_string(), t.as_bytes().to_vec()))
            .collect();
        let names = files.iter().map(|(n, _)| n.clone()).collect();
        (files, names)
    }

    #[test]
    fn files_are_exchanged_and_brought_back() {
        let place = Place::new(
            "替换",
            &[(PROGRAM, "1"), (LICENCE, "a"), ("uninstall.exe", "u")],
        );
        // Left behind by an update that was cut off.
        std::fs::write(old(&place.0, PROGRAM), "0").unwrap();
        let (new, names) = files(&[
            (PROGRAM, "2"),
            (LICENCE, "b"),
            ("THIRD-PARTY-NOTICES.md", "n"),
        ]);
        stage(&place.0, &new).unwrap();
        swap(&place.0, &names, SOON).unwrap();
        let updated = [
            (PROGRAM, "2"),
            (LICENCE, "b"),
            ("THIRD-PARTY-NOTICES.md", "n"),
            ("uninstall.exe", "u"),
        ];
        let kept = [("yehan.exe.old", "1"), ("LICENSE.txt.old", "a")];
        place.has(&[&updated[..], &kept].concat());
        restore(&place.0, &names, SOON).unwrap();
        place.has(&[(PROGRAM, "1"), (LICENCE, "a"), ("uninstall.exe", "u")]);

        stage(&place.0, &new).unwrap();
        swap(&place.0, &names, SOON).unwrap();
        tidy(&place.0, SOON);
        place.has(&updated);
    }

    #[test]
    fn nothing_changes_when_a_file_is_held() {
        let before = [(PROGRAM, "1"), (LICENCE, "a")];
        let place = Place::new("占用", &before);
        let (new, names) = files(&[(PROGRAM, "2"), (LICENCE, "b")]);
        stage(&place.0, &new).unwrap();
        let hold = |name: &str| {
            let mut alone = std::fs::OpenOptions::new();
            alone
                .read(true)
                .share_mode(1)
                .open(place.0.join(name))
                .unwrap()
        };
        let held = hold(PROGRAM);
        assert!(swap(&place.0, &names, SOON).is_err());
        place.has(&before);
        drop(held);

        // The new file is held instead, after the old one has already moved.
        stage(&place.0, &new).unwrap();
        let held = hold("yehan.exe.new");
        assert!(swap(&place.0, &names, SOON).is_err());
        assert_eq!(std::fs::read(place.0.join(PROGRAM)).unwrap(), b"1");
        drop(held);
        tidy(&place.0, SOON);
        place.has(&before);

        // Nothing was staged.
        assert!(swap(&place.0, &names, SOON).is_err());
        place.has(&before);

        // A short hold is waited for.
        stage(&place.0, &new).unwrap();
        let held = hold(PROGRAM);
        let letting_go = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            drop(held);
        });
        swap(&place.0, &names, Duration::from_secs(10)).unwrap();
        letting_go.join().unwrap();
        assert_eq!(std::fs::read(place.0.join(PROGRAM)).unwrap(), b"2");
    }

    #[test]
    fn staging_needs_a_folder_that_may_be_written() {
        let (new, _) = files(&[(PROGRAM, "2")]);
        assert!(stage(Path::new(r"C:\没有 这个文件夹"), &new).is_err());
    }
}
