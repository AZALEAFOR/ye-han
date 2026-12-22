//! Authenticode verification (WinVerifyTrust, offline-safe) and signer check.
//!
//! Embedded signatures are verified directly. Files without an embedded signature
//! are looked up in the system catalogs (so e.g. a copy of a catalog-signed
//! Windows binary is reported as "signed by someone else", not "unsigned").
//! Results are cached by (path, length, mtime).

use std::collections::HashMap;
use std::ffi::c_void;
use std::fs::File;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::UNIX_EPOCH;

use windows_sys::Win32::Foundation::{GENERIC_READ, HANDLE, HWND};
use windows_sys::Win32::Security::Cryptography::Catalog::{
    CryptCATAdminAcquireContext2, CryptCATAdminCalcHashFromFileHandle2,
    CryptCATAdminEnumCatalogFromHash, CryptCATAdminReleaseCatalogContext,
    CryptCATAdminReleaseContext, CryptCATCatalogInfoFromContext, CATALOG_INFO,
};
use windows_sys::Win32::Security::Cryptography::{
    szOID_ORGANIZATION_NAME, CertGetNameStringW, CERT_CONTEXT, CERT_NAME_ATTR_TYPE,
    CERT_NAME_SIMPLE_DISPLAY_TYPE,
};
use windows_sys::Win32::Security::WinTrust::{
    WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust,
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_CATALOG_INFO, WINTRUST_DATA, WINTRUST_DATA_0,
    WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_CATALOG, WTD_CHOICE_FILE,
    WTD_REVOCATION_CHECK_NONE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY,
    WTD_UI_NONE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, OPEN_EXISTING,
};

use crate::util::{path_key, wide, OwnedHandle};

/// Outcome of a signature check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignatureVerdict {
    /// Valid signature whose signer is a NetEase entity.
    NetEase,
    /// Valid signature by someone else.
    OtherSigner,
    /// No signature, broken signature, or the file could not be checked.
    Invalid,
}

const TRUST_E_NOSIGNATURE: i32 = 0x800B_0100_u32 as i32;

type CacheKey = (String, u64, u128);

fn cache() -> &'static Mutex<HashMap<CacheKey, SignatureVerdict>> {
    static CACHE: OnceLock<Mutex<HashMap<CacheKey, SignatureVerdict>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Verify `path`, using the (path, len, mtime) cache.
pub fn verify(path: &Path) -> SignatureVerdict {
    let Ok(meta) = std::fs::metadata(path) else {
        return SignatureVerdict::Invalid;
    };
    if !meta.is_file() {
        return SignatureVerdict::Invalid;
    }
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let key = (path_key(path), meta.len(), mtime);
    if let Some(v) = cache().lock().ok().and_then(|c| c.get(&key).copied()) {
        return v;
    }
    let v = verify_uncached(path);
    if let Ok(mut c) = cache().lock() {
        if c.len() > 256 {
            c.clear();
        }
        c.insert(key, v);
    }
    v
}

fn verify_uncached(path: &Path) -> SignatureVerdict {
    let file = wide(path);
    match verify_embedded(&file, std::ptr::null_mut()) {
        Ok(signer) => classify_signer(signer.as_deref()),
        Err(hr) if hr == TRUST_E_NOSIGNATURE => match verify_catalog(path, &file) {
            Some(signer) => classify_signer(signer.as_deref()),
            None => SignatureVerdict::Invalid,
        },
        Err(_) => SignatureVerdict::Invalid,
    }
}

pub(crate) fn hold_netease_signed(path: &Path) -> Option<File> {
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
        .ok()?;
    // Through the handle, so what is checked is the very file being held. NetEase signs
    // its files themselves; the system catalogs need no look.
    let signer = verify_embedded(&wide(path), held.as_raw_handle()).ok()?;
    (classify_signer(signer.as_deref()) == SignatureVerdict::NetEase).then_some(held)
}

/// `true` when the signer organisation / common name names NetEase.
pub(crate) fn signer_is_netease(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.contains("netease") || name.contains("网易")
}

fn classify_signer(signer: Option<&str>) -> SignatureVerdict {
    match signer {
        Some(s) if signer_is_netease(s) => SignatureVerdict::NetEase,
        _ => SignatureVerdict::OtherSigner,
    }
}

fn base_trust_data() -> WINTRUST_DATA {
    // SAFETY: WINTRUST_DATA is a plain C struct; all-zero is a valid initial state
    // (null pointers, zero flags) that we then fill in.
    let mut d: WINTRUST_DATA = unsafe { std::mem::zeroed() };
    d.cbStruct = std::mem::size_of::<WINTRUST_DATA>() as u32;
    d.dwUIChoice = WTD_UI_NONE;
    d.fdwRevocationChecks = WTD_REVOKE_NONE;
    d.dwStateAction = WTD_STATEACTION_VERIFY;
    // Offline-safe: never go to the network for revocation or chain building.
    d.dwProvFlags = WTD_REVOCATION_CHECK_NONE | WTD_CACHE_ONLY_URL_RETRIEVAL;
    d
}

/// Run WinVerifyTrust on prepared data; on success read the signer name. Always
/// releases the state data. Returns `Err(hresult)` when not trusted.
fn run_trust(data: &mut WINTRUST_DATA) -> Result<Option<String>, i32> {
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: `data` is fully initialised and every pointer it holds (file/catalog
    // info and their strings) is owned by the caller and outlives this call.
    let hr = unsafe {
        WinVerifyTrust(
            std::ptr::null_mut::<c_void>() as HWND,
            &mut action,
            (data as *mut WINTRUST_DATA).cast(),
        )
    };
    let signer = if hr == 0 { signer_name(data) } else { None };
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    // SAFETY: same data, now asking WinVerifyTrust to free hWVTStateData; valid even
    // when verification failed.
    unsafe {
        WinVerifyTrust(
            std::ptr::null_mut::<c_void>() as HWND,
            &mut action,
            (data as *mut WINTRUST_DATA).cast(),
        );
    }
    if hr == 0 {
        Ok(signer)
    } else {
        Err(hr)
    }
}

fn signer_name(data: &WINTRUST_DATA) -> Option<String> {
    // SAFETY: hWVTStateData came from a successful WTD_STATEACTION_VERIFY and is not
    // closed yet; the provider structures it points to stay valid until CLOSE. Every
    // pointer is null-checked before being dereferenced.
    unsafe {
        let prov = WTHelperProvDataFromStateData(data.hWVTStateData);
        if prov.is_null() {
            return None;
        }
        let sgnr = WTHelperGetProvSignerFromChain(prov, 0, 0, 0);
        if sgnr.is_null() || (*sgnr).csCertChain == 0 || (*sgnr).pasCertChain.is_null() {
            return None;
        }
        let cert: *const CERT_CONTEXT = (*(*sgnr).pasCertChain).pCert;
        if cert.is_null() {
            return None;
        }
        let org = cert_name(
            cert,
            CERT_NAME_ATTR_TYPE,
            szOID_ORGANIZATION_NAME as *const c_void,
        );
        let cn = cert_name(cert, CERT_NAME_SIMPLE_DISPLAY_TYPE, std::ptr::null());
        match (org, cn) {
            (Some(o), Some(c)) => Some(format!("{o} / {c}")),
            (o, c) => o.or(c),
        }
    }
}

/// # Safety
/// `cert` must be a valid certificate context; `para` must match `kind`.
unsafe fn cert_name(cert: *const CERT_CONTEXT, kind: u32, para: *const c_void) -> Option<String> {
    let mut buf = [0u16; 512];
    // SAFETY: buffer length passed matches `buf`; the function NUL-terminates.
    let n = unsafe { CertGetNameStringW(cert, kind, 0, para, buf.as_mut_ptr(), buf.len() as u32) };
    if n <= 1 {
        return None;
    }
    let s = String::from_utf16_lossy(&buf[..(n as usize - 1)]);
    let s = s.trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// `handle`: `file` opened for reading, or null to let Windows open it.
fn verify_embedded(file: &[u16], handle: HANDLE) -> Result<Option<String>, i32> {
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: file.as_ptr(),
        hFile: handle,
        pgKnownSubject: std::ptr::null_mut(),
    };
    let mut data = base_trust_data();
    data.dwUnionChoice = WTD_CHOICE_FILE;
    data.Anonymous = WINTRUST_DATA_0 { pFile: &mut info };
    run_trust(&mut data)
}

/// RAII for a catalog admin context (+ optional catalog info context).
struct CatAdmin(isize);
impl Drop for CatAdmin {
    fn drop(&mut self) {
        // SAFETY: context acquired by CryptCATAdminAcquireContext2, released once.
        unsafe {
            CryptCATAdminReleaseContext(self.0 as _, 0);
        }
    }
}
struct CatInfo<'a>(&'a CatAdmin, isize);
impl Drop for CatInfo<'_> {
    fn drop(&mut self) {
        // SAFETY: info context returned by CryptCATAdminEnumCatalogFromHash for this admin.
        unsafe {
            CryptCATAdminReleaseCatalogContext(self.0 .0 as _, self.1 as _, 0);
        }
    }
}

/// Look the file's hash up in the system catalogs and verify that catalog.
/// `None` = not in any catalog / could not be checked.
fn verify_catalog(path: &Path, file: &[u16]) -> Option<Option<String>> {
    let sha256 = wide("SHA256");
    let mut admin_raw = 0isize;
    // SAFETY: out-pointer is valid; a null subsystem GUID means "default".
    let ok = unsafe {
        CryptCATAdminAcquireContext2(
            (&mut admin_raw as *mut isize).cast(),
            std::ptr::null(),
            sha256.as_ptr(),
            std::ptr::null(),
            0,
        )
    };
    if ok == 0 {
        return None;
    }
    let admin = CatAdmin(admin_raw);

    let wpath = wide(path);
    // SAFETY: valid NUL-terminated path; read-only open, handle owned by OwnedHandle.
    let h = unsafe {
        CreateFileW(
            wpath.as_ptr(),
            GENERIC_READ,
            FILE_SHARE_READ,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            std::ptr::null_mut(),
        )
    };
    let fh = OwnedHandle::new(h)?;

    let mut cb: u32 = 0;
    // SAFETY: size query with a null buffer.
    unsafe {
        CryptCATAdminCalcHashFromFileHandle2(
            admin.0 as _,
            fh.raw(),
            &mut cb,
            std::ptr::null_mut(),
            0,
        )
    };
    if cb == 0 || cb > 128 {
        return None;
    }
    let mut hash = vec![0u8; cb as usize];
    // SAFETY: `hash` has `cb` writable bytes.
    let ok = unsafe {
        CryptCATAdminCalcHashFromFileHandle2(admin.0 as _, fh.raw(), &mut cb, hash.as_mut_ptr(), 0)
    };
    if ok == 0 {
        return None;
    }
    // SAFETY: hash buffer valid for `cb` bytes; null "previous" starts enumeration.
    let info_raw = unsafe {
        CryptCATAdminEnumCatalogFromHash(admin.0 as _, hash.as_ptr(), cb, 0, std::ptr::null_mut())
    } as isize;
    if info_raw == 0 {
        return None;
    }
    let info = CatInfo(&admin, info_raw);

    // SAFETY: CATALOG_INFO is a plain struct; zeroed then cbStruct set as required.
    let mut ci: CATALOG_INFO = unsafe { std::mem::zeroed() };
    ci.cbStruct = std::mem::size_of::<CATALOG_INFO>() as u32;
    // SAFETY: valid info context and out struct.
    if unsafe { CryptCATCatalogInfoFromContext(info.1 as _, &mut ci, 0) } == 0 {
        return None;
    }

    let tag: String = hash.iter().map(|b| format!("{b:02X}")).collect();
    let wtag = wide(&tag);
    let mut cat = WINTRUST_CATALOG_INFO {
        cbStruct: std::mem::size_of::<WINTRUST_CATALOG_INFO>() as u32,
        dwCatalogVersion: 0,
        pcwszCatalogFilePath: ci.wszCatalogFile.as_ptr(),
        pcwszMemberTag: wtag.as_ptr(),
        pcwszMemberFilePath: file.as_ptr(),
        hMemberFile: fh.raw(),
        pbCalculatedFileHash: hash.as_mut_ptr(),
        cbCalculatedFileHash: cb,
        pcCatalogContext: std::ptr::null_mut(),
        hCatAdmin: admin.0 as _,
    };
    let mut data = base_trust_data();
    data.dwUnionChoice = WTD_CHOICE_CATALOG;
    data.Anonymous = WINTRUST_DATA_0 { pCatalog: &mut cat };
    let r = run_trust(&mut data).ok();
    drop(info);
    drop(fh);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signer_names() {
        assert!(signer_is_netease("NetEase (Hangzhou) Network Co., Ltd"));
        assert!(signer_is_netease("网易（杭州）网络有限公司"));
        assert!(!signer_is_netease(
            "Microsoft Corporation / Microsoft Windows"
        ));
    }
}
