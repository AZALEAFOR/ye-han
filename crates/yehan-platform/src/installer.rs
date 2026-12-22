//! Recognising NSIS installers by their first header.

use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

/// NSIS looks for its own header at multiples of this.
const BLOCK: usize = 512;
/// 0xDEADBEEF and the magic text, right behind the four bytes of flags.
const MAGIC: &[u8; 16] = b"\xEF\xBE\xAD\xDENullsoftInst";
/// Flag of the uninstaller, which is otherwise built alike.
const UNINSTALL: u8 = 1;

pub(crate) fn is_installer(path: &Path) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    let mut file = BufReader::with_capacity(128 * BLOCK, file);
    let mut block = Vec::with_capacity(BLOCK);
    loop {
        block.clear();
        if (&mut file)
            .take(BLOCK as u64)
            .read_to_end(&mut block)
            .is_err()
        {
            return false;
        }
        match block.get(4..4 + MAGIC.len()) {
            Some(magic) if magic == MAGIC => return block[0] & UNINSTALL == 0,
            Some(_) => {}
            None => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_header_at_block_starts_only() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("夜函 安装.exe");
        let check = |offset: usize, flags: u8, tail: usize| {
            let mut data = vec![0x4Du8; offset];
            data.extend([flags, 0, 0, 0]);
            data.extend(MAGIC);
            data.resize(data.len() + tail, 0);
            std::fs::write(&path, data).unwrap();
            is_installer(&path)
        };
        assert!(check(0, 0, 0));
        assert!(check(512, 0, 8));
        assert!(check(512 * 300, 4, 100_000), "beyond the first buffer");
        assert!(!check(100, 0, 2_000), "not aligned");
        assert!(!check(512, UNINSTALL, 8), "uninstaller");
        std::fs::write(&path, vec![0u8; 70_000]).unwrap();
        assert!(!is_installer(&path));
        std::fs::write(&path, b"").unwrap();
        assert!(!is_installer(&path));
        assert!(!is_installer(&tmp.path().join("missing.exe")));
        assert!(!is_installer(tmp.path()), "folder");
    }
}
