//! The delta compression built into Windows (`msdelta.dll`).
//!
//! Loaded when it is needed: a Windows without it must still start 夜函, which then takes
//! the whole installer.

use std::ffi::c_void;
use std::sync::OnceLock;

use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{GetLastError, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

/// `DELTA_INPUT`
#[repr(C)]
#[derive(Clone, Copy)]
struct Input {
    start: *const c_void,
    size: usize,
    editable: BOOL,
}

/// `DELTA_OUTPUT`
#[repr(C)]
struct Output {
    start: *mut c_void,
    size: usize,
}

type Create = unsafe extern "system" fn(
    file_types: i64,
    set_flags: i64,
    reset_flags: i64,
    source: Input,
    target: Input,
    source_options: Input,
    target_options: Input,
    global_options: Input,
    target_time: *const c_void,
    hash: u32,
    delta: *mut Output,
) -> BOOL;
type Apply = unsafe extern "system" fn(i64, Input, Input, *mut Output) -> BOOL;
type Free = unsafe extern "system" fn(*mut c_void) -> BOOL;

struct Library {
    create: Create,
    apply: Apply,
    free: Free,
}

/// `DELTA_FILE_TYPE_SET_EXECUTABLES`: programs are taken as such, everything else as bytes.
const FILE_TYPES: i64 = 0x0F;
/// `DELTA_FLAG_IGNORE_FILE_SIZE_LIMIT`: more than 32 MB is fine as well.
const NO_SIZE_LIMIT: i64 = 1 << 17;
/// The result is compared with a SHA-256 of ours; Windows needs none of its own.
const NO_HASH: u32 = 0;

impl Input {
    fn of(data: &[u8]) -> Input {
        Input {
            start: data.as_ptr().cast(),
            size: data.len(),
            editable: 0,
        }
    }

    const NONE: Input = Input {
        start: std::ptr::null(),
        size: 0,
        editable: 0,
    };
}

fn library() -> Option<&'static Library> {
    static LIBRARY: OnceLock<Option<Library>> = OnceLock::new();
    LIBRARY.get_or_init(load).as_ref()
}

fn load() -> Option<Library> {
    let name: Vec<u16> = "msdelta.dll\0".encode_utf16().collect();
    // SAFETY: NUL-terminated name; only the system folder is searched. Never unloaded.
    let module: HMODULE = unsafe {
        LoadLibraryExW(
            name.as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    };
    if module.is_null() {
        return None;
    }
    // SAFETY: a loaded module and NUL-terminated names; the signatures are those of
    // msdelta.h for these names.
    unsafe {
        let find = |name: &std::ffi::CStr| GetProcAddress(module, name.as_ptr().cast());
        Some(Library {
            create: std::mem::transmute::<unsafe extern "system" fn() -> isize, Create>(find(
                c"CreateDeltaB",
            )?),
            apply: std::mem::transmute::<unsafe extern "system" fn() -> isize, Apply>(find(
                c"ApplyDeltaB",
            )?),
            free: std::mem::transmute::<unsafe extern "system" fn() -> isize, Free>(find(
                c"DeltaFree",
            )?),
        })
    }
}

/// Windows' error code; `None` when this Windows cannot do it at all.
pub type Failure = Option<u32>;

fn run(call: impl FnOnce(&Library, *mut Output) -> BOOL) -> Result<Vec<u8>, Failure> {
    let library = library().ok_or(None)?;
    let mut output = Output {
        start: std::ptr::null_mut(),
        size: 0,
    };
    if call(library, &mut output) == 0 {
        // SAFETY: reads the thread's last error, set by the call directly above.
        return Err(Some(unsafe { GetLastError() }));
    }
    if output.start.is_null() {
        return Ok(Vec::new());
    }
    // SAFETY: after success the buffer holds `size` bytes; it is freed once, by its owner.
    unsafe {
        let data = std::slice::from_raw_parts(output.start.cast::<u8>(), output.size).to_vec();
        (library.free)(output.start);
        Ok(data)
    }
}

/// What turns `source` into `target`. Takes about half a minute for a program of 20 MB.
pub fn create(source: &[u8], target: &[u8]) -> Result<Vec<u8>, Failure> {
    run(|library, output| {
        // SAFETY: the inputs describe slices that live until the call returns.
        unsafe {
            (library.create)(
                FILE_TYPES,
                NO_SIZE_LIMIT,
                0,
                Input::of(source),
                Input::of(target),
                Input::NONE,
                Input::NONE,
                Input::NONE,
                std::ptr::null(),
                NO_HASH,
                output,
            )
        }
    })
}

/// The caller has made sure that `delta` is one of ours.
pub fn apply(source: &[u8], delta: &[u8]) -> Result<Vec<u8>, Failure> {
    // SAFETY: as in `create`.
    run(|library, output| unsafe {
        (library.apply)(0, Input::of(source), Input::of(delta), output)
    })
}
