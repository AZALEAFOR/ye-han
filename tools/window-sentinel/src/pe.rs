//! Minimal PE header reader: the optional header's `Subsystem` field.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subsystem {
    /// IMAGE_SUBSYSTEM_WINDOWS_GUI (2)
    Gui,
    /// IMAGE_SUBSYSTEM_WINDOWS_CUI (3)
    Cui,
    Other(u16),
}

impl Subsystem {
    pub fn label(self) -> String {
        match self {
            Subsystem::Gui => "GUI".into(),
            Subsystem::Cui => "CUI".into(),
            Subsystem::Other(n) => format!("OTHER({n})"),
        }
    }
}

fn bad(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.to_string())
}

pub fn read_subsystem(path: &Path) -> io::Result<Subsystem> {
    let mut f = File::open(path)?;
    let mut dos = [0u8; 64];
    f.read_exact(&mut dos)?;
    if &dos[0..2] != b"MZ" {
        return Err(bad("not an MZ image"));
    }
    let e_lfanew = u32::from_le_bytes([dos[60], dos[61], dos[62], dos[63]]) as u64;
    f.seek(SeekFrom::Start(e_lfanew))?;
    // Signature (4) + COFF file header (20) + optional header up to Subsystem (68 + 2).
    let mut hdr = [0u8; 4 + 20 + 70];
    f.read_exact(&mut hdr)?;
    if &hdr[0..4] != b"PE\0\0" {
        return Err(bad("missing PE signature"));
    }
    let opt = 24;
    let magic = u16::from_le_bytes([hdr[opt], hdr[opt + 1]]);
    if magic != 0x10b && magic != 0x20b {
        return Err(bad("unknown optional header magic"));
    }
    // Subsystem sits at offset 68 in both PE32 and PE32+ optional headers.
    let sub = u16::from_le_bytes([hdr[opt + 68], hdr[opt + 69]]);
    Ok(match sub {
        2 => Subsystem::Gui,
        3 => Subsystem::Cui,
        n => Subsystem::Other(n),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn system_binaries() {
        let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let sys = Path::new(&windir).join("System32");
        assert_eq!(
            read_subsystem(&sys.join("cmd.exe")).unwrap(),
            Subsystem::Cui
        );
        // conhost.exe is itself a GUI-subsystem image: it is caught by name, not by subsystem.
        assert_eq!(
            read_subsystem(&sys.join("conhost.exe")).unwrap(),
            Subsystem::Gui
        );
        assert_eq!(
            read_subsystem(&sys.join("WindowsPowerShell/v1.0/powershell.exe")).unwrap(),
            Subsystem::Cui
        );
        assert_eq!(
            read_subsystem(&sys.join("notepad.exe")).unwrap(),
            Subsystem::Gui
        );
        assert_eq!(
            read_subsystem(&Path::new(&windir).join("explorer.exe")).unwrap(),
            Subsystem::Gui
        );
    }
}
