//! Find `.lnk` shortcuts whose target is the game, resolved through the Shell's own
//! `IShellLinkW` + `IPersistFile` COM objects (no PowerShell, no `Resolve()` so no
//! UI and no network search).

use std::ffi::c_void;
use std::path::{Path, PathBuf};

use windows_sys::core::{GUID, HRESULT};
use windows_sys::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows_sys::Win32::UI::Shell::{
    FOLDERID_CommonStartMenu, FOLDERID_Desktop, FOLDERID_PublicDesktop, FOLDERID_StartMenu,
    SHGetKnownFolderPath,
};

use crate::util::{file_name_is, from_wide_ptr, pathbuf_from_wide, wide, with_com_thread};

const CLSID_SHELL_LINK: GUID = GUID::from_u128(0x00021401_0000_0000_c000_000000000046);
const IID_ISHELL_LINK_W: GUID = GUID::from_u128(0x000214f9_0000_0000_c000_000000000046);
const IID_IPERSIST_FILE: GUID = GUID::from_u128(0x0000010b_0000_0000_c000_000000000046);
const STGM_READ: u32 = 0;
const MAX_LNK_FILES: usize = 600;
const MAX_DEPTH: usize = 4;

// Minimal vtable prefixes (only the slots we call; layout per ShObjIdl/ObjIdl).
#[repr(C)]
struct IUnknownVtbl {
    query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}
#[repr(C)]
struct IShellLinkWVtbl {
    base: IUnknownVtbl,
    get_path: unsafe extern "system" fn(*mut c_void, *mut u16, i32, *mut c_void, u32) -> HRESULT,
}
#[repr(C)]
struct IPersistFileVtbl {
    base: IUnknownVtbl,
    get_class_id: unsafe extern "system" fn(*mut c_void, *mut GUID) -> HRESULT,
    is_dirty: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    load: unsafe extern "system" fn(*mut c_void, *const u16, u32) -> HRESULT,
}

/// Owned COM interface pointer released on drop.
struct ComPtr(*mut c_void);
impl ComPtr {
    /// # Safety
    /// `self.0` must be a live interface whose vtable starts with `T`.
    unsafe fn vtbl<T>(&self) -> &T {
        // SAFETY: a COM object's first field is a pointer to its vtable.
        unsafe { &**(self.0 as *mut *const T) }
    }
}
impl Drop for ComPtr {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: every COM interface starts with IUnknown; we own one reference.
            unsafe { (self.vtbl::<IUnknownVtbl>().release)(self.0) };
        }
    }
}

fn known_folder(id: &GUID) -> Option<PathBuf> {
    let mut p: *mut u16 = std::ptr::null_mut();
    // SAFETY: valid folder id and out-pointer; the returned buffer is freed below.
    let hr = unsafe { SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut p) };
    // SAFETY: on success `p` is a NUL-terminated string allocated with CoTaskMemAlloc.
    let path = if hr >= 0 {
        unsafe { from_wide_ptr(p) }.map(PathBuf::from)
    } else {
        None
    };
    if !p.is_null() {
        // SAFETY: freeing the shell-allocated buffer exactly once (also required on failure).
        unsafe { CoTaskMemFree(p as *const c_void) };
    }
    path
}

fn collect_lnk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > MAX_DEPTH || out.len() >= MAX_LNK_FILES {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        if out.len() >= MAX_LNK_FILES {
            return;
        }
        let Ok(ft) = entry.file_type() else { continue };
        let path = entry.path();
        if ft.is_dir() {
            collect_lnk(&path, depth + 1, out);
        } else if ft.is_file()
            && path
                .extension()
                .map(|e| e.to_string_lossy().eq_ignore_ascii_case("lnk"))
                .unwrap_or(false)
        {
            out.push(path);
        }
    }
}

/// Resolve the target path of one `.lnk` (must run on a COM-initialised thread).
fn link_target(lnk: &Path) -> Option<PathBuf> {
    let mut raw: *mut c_void = std::ptr::null_mut();
    // SAFETY: standard in-proc activation of the Shell link object; out-pointer valid.
    let hr = unsafe {
        CoCreateInstance(
            &CLSID_SHELL_LINK,
            std::ptr::null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_ISHELL_LINK_W,
            &mut raw,
        )
    };
    if hr < 0 || raw.is_null() {
        return None;
    }
    let link = ComPtr(raw);
    let mut pf_raw: *mut c_void = std::ptr::null_mut();
    // SAFETY: `link` is a live IShellLinkW; QueryInterface writes an owned pointer.
    let hr = unsafe {
        (link.vtbl::<IUnknownVtbl>().query_interface)(link.0, &IID_IPERSIST_FILE, &mut pf_raw)
    };
    if hr < 0 || pf_raw.is_null() {
        return None;
    }
    let pf = ComPtr(pf_raw);
    let wlnk = wide(lnk);
    // SAFETY: `pf` is a live IPersistFile; read-only load of a NUL-terminated path.
    let hr = unsafe { (pf.vtbl::<IPersistFileVtbl>().load)(pf.0, wlnk.as_ptr(), STGM_READ) };
    if hr < 0 {
        return None;
    }
    let mut buf = vec![0u16; 1024];
    // SAFETY: `buf` has `len` u16s; null find-data is allowed; flags 0 = long path.
    let hr = unsafe {
        (link.vtbl::<IShellLinkWVtbl>().get_path)(
            link.0,
            buf.as_mut_ptr(),
            buf.len() as i32,
            std::ptr::null_mut(),
            0,
        )
    };
    if hr != 0 {
        // S_FALSE (1) = no path (e.g. a shell-namespace target).
        return None;
    }
    let p = pathbuf_from_wide(&buf);
    (!p.as_os_str().is_empty()).then_some(p)
}

/// Targets of desktop / start-menu shortcuts that point to an `exe_name` file.
pub(crate) fn shortcut_targets(exe_name: &'static str) -> Vec<PathBuf> {
    with_com_thread(move || {
        let mut lnks = Vec::new();
        for id in [
            &FOLDERID_Desktop,
            &FOLDERID_PublicDesktop,
            &FOLDERID_StartMenu,
            &FOLDERID_CommonStartMenu,
        ] {
            if let Some(dir) = known_folder(id) {
                collect_lnk(&dir, 0, &mut lnks);
            }
        }
        let mut out: Vec<PathBuf> = Vec::new();
        for lnk in lnks {
            if let Some(t) = link_target(&lnk) {
                if file_name_is(&t, exe_name) && !out.iter().any(|o| crate::util::same_path(o, &t))
                {
                    out.push(t);
                }
            }
        }
        out
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_folders_resolve() {
        let d = with_com_thread(|| known_folder(&FOLDERID_Desktop)).flatten();
        assert!(d.is_some_and(|p| p.is_dir()));
    }

    #[test]
    fn scanning_does_not_panic() {
        let _ = shortcut_targets("dwrg.exe");
    }

    type SetPathFn = unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT;
    type SaveFn = unsafe extern "system" fn(*mut c_void, *const u16, i32) -> HRESULT;

    /// Test-only: write a `.lnk` pointing at `target` (IShellLinkW::SetPath = slot 20,
    /// IPersistFile::Save = slot 6).
    fn write_link(lnk: &Path, target: &Path) -> bool {
        let mut raw: *mut c_void = std::ptr::null_mut();
        // SAFETY: same activation as in `link_target`; slots per ShObjIdl/ObjIdl vtable order.
        unsafe {
            if CoCreateInstance(
                &CLSID_SHELL_LINK,
                std::ptr::null_mut(),
                CLSCTX_INPROC_SERVER,
                &IID_ISHELL_LINK_W,
                &mut raw,
            ) < 0
            {
                return false;
            }
            let link = ComPtr(raw);
            let vt = *(link.0 as *const *const usize);
            let set_path: SetPathFn = std::mem::transmute(*vt.add(20));
            let t = wide(target);
            if set_path(link.0, t.as_ptr()) < 0 {
                return false;
            }
            let mut pf_raw = std::ptr::null_mut();
            if (link.vtbl::<IUnknownVtbl>().query_interface)(
                link.0,
                &IID_IPERSIST_FILE,
                &mut pf_raw,
            ) < 0
            {
                return false;
            }
            let pf = ComPtr(pf_raw);
            let vt = *(pf.0 as *const *const usize);
            let save: SaveFn = std::mem::transmute(*vt.add(6));
            let l = wide(lnk);
            save(pf.0, l.as_ptr(), 1) >= 0
        }
    }

    #[test]
    fn resolves_link_in_chinese_path() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path().join("测试 目录").join("第五人格 游戏");
        std::fs::create_dir_all(&game).unwrap();
        let exe = game.join("dwrg.exe");
        std::fs::write(&exe, b"").unwrap();
        let lnk = tmp.path().join("第五人格 快捷方式.lnk");
        let (lnk2, exe2) = (lnk.clone(), exe.clone());
        let target = with_com_thread(move || {
            assert!(write_link(&lnk2, &exe2), "write lnk");
            link_target(&lnk2)
        })
        .flatten()
        .expect("resolved target");
        assert!(crate::util::same_path(&target, &exe), "{target:?}");
        assert!(lnk.is_file());
    }
}
