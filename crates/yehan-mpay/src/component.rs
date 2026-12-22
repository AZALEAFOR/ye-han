//! Binding to the login component's C++ interface (`Mpay::CMpay_Interface`, 4.10).

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows_sys::Win32::Foundation::{GetLastError, HMODULE, HWND};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
};

/// Channel under which the game accepts a launcher-side login.
pub const LAUNCHER_CHANNEL: &str = "a50_sdk_cn";
/// The launcher's own identifier. NetEase's server offers phone, e-mail and QR
/// sign-in to it; to the PC game's identifier (`…-g-h55`) it offers QR only
/// (both checked against `/mpay/games/<id>/login_methods` on 2026-12-22).
pub const LAUNCHER_ID: &str = "aecglf6ee4aaaarz-g-a50";
/// The component's identifier for 第五人格.
pub const GAME_ID: &str = "aecfrt3rmaaaaajl-g-h55";

#[derive(Debug, thiserror::Error)]
pub enum ComponentError {
    #[error("登录组件加载失败（{0}）")]
    Load(u32),
    #[error("登录组件缺少接口：{0}")]
    Missing(&'static str),
    #[error("登录组件没有创建成功")]
    Create,
    #[error("参数含有无效字符")]
    BadArgument,
}

impl ComponentError {
    pub fn code(&self) -> i32 {
        match self {
            Self::Load(c) => *c as i32,
            Self::Missing(_) => -10,
            Self::Create => -11,
            Self::BadArgument => -12,
        }
    }
}

/// What the component reported when a sign-in ended.
#[derive(Clone, Default)]
pub struct SignIn {
    pub code: u32,
    pub uid: String,
    pub device_id: String,
    pub token: String,
    /// Raw JSON with the channel details; empty for NetEase accounts.
    pub ext: String,
}

impl SignIn {
    pub fn ext_json(&self) -> serde_json::Value {
        serde_json::from_str(&self.ext).unwrap_or(serde_json::Value::Null)
    }

    fn ext_text(&self, key: &str) -> Option<String> {
        self.ext_json()
            .get(key)?
            .as_str()
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
    }

    /// `netease`, or the channel the account belongs to.
    pub fn login_channel(&self) -> String {
        self.ext_text("src_app_channel")
            .unwrap_or_else(|| "netease".into())
    }

    /// The channel name used when a scan is confirmed.
    pub fn scan_channel(&self) -> String {
        self.ext_text("src_app_channel2")
            .unwrap_or_else(|| self.login_channel())
    }
}

impl std::fmt::Debug for SignIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "SignIn {{ code: {}, uid: {} chars, token: {} chars, ext: {} chars }}",
            self.code,
            self.uid.len(),
            self.token.len(),
            self.ext.len()
        )
    }
}

/// Called on the thread that pumps the component's messages.
pub trait Events {
    fn signed_in(&self, result: SignIn);
    fn ticket(&self, code: i32, ticket: String);
    /// Every other callback, by its position in the interface.
    fn other(&self, index: usize, arg: isize);
    fn log(&self, _line: &str) {}
}

type Create = unsafe extern "C" fn() -> *mut c_void;
type Init = unsafe extern "C" fn(
    *mut c_void,
    *const c_char,
    *const c_char,
    *const c_char,
    *const c_char,
    *const c_char,
    *mut c_void,
    c_int,
) -> c_int;
type Login = unsafe extern "C" fn(*mut c_void, c_int, c_int);
type Plain = unsafe extern "C" fn(*mut c_void);
type SetOption = unsafe extern "C" fn(*const c_char, *const c_void);
type SetResPath = unsafe extern "C" fn(*mut c_void, c_int, *const c_char) -> c_int;
type SetLogHook = unsafe extern "C" fn(*mut c_void, unsafe extern "C" fn(*const c_char));

const SLOTS: usize = 40;

#[repr(C)]
struct Callbacks {
    vtable: *const [*const c_void; SLOTS],
    padding: [u8; 4096],
}

/// The component keeps raw pointers to everything it is given, so one instance
/// lives until the process ends.
pub struct Component {
    module: HMODULE,
    instance: *mut c_void,
}

thread_local! {
    static EVENTS: std::cell::RefCell<Option<std::rc::Rc<dyn Events>>> =
        const { std::cell::RefCell::new(None) };
}

fn events() -> Option<std::rc::Rc<dyn Events>> {
    EVENTS.with(|e| e.try_borrow().ok().and_then(|e| e.clone()))
}

unsafe fn text(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}

unsafe extern "C" fn on_log(line: *const c_char) {
    if let Some(e) = events() {
        e.log(&text(line));
    }
}

unsafe extern "C" fn on_sign_in(_this: *mut c_void, code: u32, info: *const *const c_char) {
    let mut result = SignIn {
        code,
        ..SignIn::default()
    };
    if code == 0 && !info.is_null() {
        result.uid = text(*info);
        result.device_id = text(*info.add(1));
        result.token = text(*info.add(2));
        result.ext = text(*info.add(8));
    }
    if let Some(e) = events() {
        e.signed_in(result);
    }
}

unsafe extern "C" fn on_ticket(_this: *mut c_void, code: c_int, ticket: *const c_char) {
    let ticket = if code == 0 {
        text(ticket)
    } else {
        String::new()
    };
    if let Some(e) = events() {
        e.ticket(code, ticket);
    }
}

unsafe extern "C" fn on_other<const I: usize>(_this: *mut c_void, arg: isize) {
    if let Some(e) = events() {
        e.other(I, arg);
    }
}

macro_rules! slots {
    ($($i:literal)*) => {{
        let mut table = [std::ptr::null::<c_void>(); SLOTS];
        $( table[$i] = on_other::<$i> as unsafe extern "C" fn(*mut c_void, isize) as *const c_void; )*
        table[1] = on_sign_in as unsafe extern "C" fn(*mut c_void, u32, *const *const c_char) as *const c_void;
        table[5] = on_ticket as unsafe extern "C" fn(*mut c_void, c_int, *const c_char) as *const c_void;
        table
    }};
}

impl Component {
    /// Loads the component. The caller has already checked the file's signature.
    pub fn load(dll: &Path, events: std::rc::Rc<dyn Events>) -> Result<Self, ComponentError> {
        let wide: Vec<u16> = dll.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: a NUL-terminated absolute path; dependencies resolve next to it.
        let module = unsafe {
            LoadLibraryExW(
                wide.as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
            )
        };
        if module.is_null() {
            return Err(ComponentError::Load(unsafe { GetLastError() }));
        }
        EVENTS.with(|e| *e.borrow_mut() = Some(events));
        let mut this = Self {
            module,
            instance: std::ptr::null_mut(),
        };
        let create: Create = this.symbol("?Create_Interface@CMpay_Interface@Mpay@@SAPEAV12@XZ")?;
        this.instance = unsafe { create() };
        if this.instance.is_null() {
            return Err(ComponentError::Create);
        }
        let hook: SetLogHook =
            this.symbol("?SetLogHook@CMpay_Interface@Mpay@@QEAAXP6AXPEBD@Z@Z")?;
        unsafe { hook(this.instance, on_log) };
        Ok(this)
    }

    fn symbol<T: Copy>(&self, name: &'static str) -> Result<T, ComponentError> {
        let c = CString::new(name).map_err(|_| ComponentError::BadArgument)?;
        // SAFETY: `T` is the function pointer type matching the decorated name.
        unsafe {
            GetProcAddress(self.module, c.as_ptr().cast())
                .map(|f| std::mem::transmute_copy::<_, T>(&f))
                .ok_or(ComponentError::Missing(name))
        }
    }

    fn set_option(&self, key: &str, value: *const c_void) -> Result<(), ComponentError> {
        let set: SetOption = self.symbol("?SetOption@CMpay_Interface@Mpay@@SAXPEBDPEBX@Z")?;
        let key = CString::new(key).map_err(|_| ComponentError::BadArgument)?;
        unsafe { set(key.as_ptr(), value) };
        Ok(())
    }

    pub fn set_text_option(&self, key: &str, value: &str) -> Result<(), ComponentError> {
        let value = CString::new(value).map_err(|_| ComponentError::BadArgument)?;
        // Leaked: the component does not document whether it copies the text.
        self.set_option(key, value.into_raw().cast())
    }

    pub fn set_int_option(&self, key: &str, value: i32) -> Result<(), ComponentError> {
        self.set_option(key, (Box::leak(Box::new(value)) as *const i32).cast())
    }

    pub fn set_parent(&self, hwnd: HWND) -> Result<(), ComponentError> {
        self.set_option(
            "mpay_option_parent_hwnd",
            (Box::leak(Box::new(hwnd)) as *const HWND).cast(),
        )
    }

    /// Selects the skin built into the component.
    pub fn use_default_skin(&self) -> Result<i32, ComponentError> {
        let set: SetResPath = self.symbol("?SetResPath@CMpay_Interface@Mpay@@QEAAHHPEBD@Z")?;
        Ok(unsafe { set(self.instance, 0, c"".as_ptr()) })
    }

    pub fn init(&self, client_id: &str) -> Result<i32, ComponentError> {
        let init: Init =
            self.symbol("?init@CMpay_Interface@Mpay@@QEAAHPEBD0000PEAVApiCallBack@2@H@Z")?;
        let table = Box::leak(Box::new(
            slots!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19
            20 21 22 23 24 25 26 27 28 29 30 31 32 33 34 35 36 37 38 39),
        ));
        let callbacks = Box::leak(Box::new(Callbacks {
            vtable: table,
            padding: [0; 4096],
        }));
        let _ = callbacks.padding.len();
        let game = CString::new(client_id)
            .map_err(|_| ComponentError::BadArgument)?
            .into_raw();
        let channel = CString::new(LAUNCHER_CHANNEL)
            .map_err(|_| ComponentError::BadArgument)?
            .into_raw();
        let empty = c"".as_ptr();
        Ok(unsafe {
            init(
                self.instance,
                game,
                empty,
                channel,
                empty,
                empty,
                (callbacks as *mut Callbacks).cast(),
                0,
            )
        })
    }

    /// Shows the login window.
    pub fn login(&self) -> Result<(), ComponentError> {
        let login: Login = self.symbol("?login@CMpay_Interface@Mpay@@QEAAXHH@Z")?;
        unsafe { login(self.instance, 1, 0) };
        Ok(())
    }

    fn plain(&self, name: &'static str) -> Result<(), ComponentError> {
        let f: Plain = self.symbol(name)?;
        unsafe { f(self.instance) };
        Ok(())
    }

    pub fn logout(&self) -> Result<(), ComponentError> {
        self.plain("?logout@CMpay_Interface@Mpay@@QEAAXXZ")
    }

    /// Asks for a one-time ticket; answered through [`Events::ticket`].
    pub fn request_ticket(&self) -> Result<(), ComponentError> {
        self.plain("?GetUserTicket@CMpay_Interface@Mpay@@QEAAXXZ")
    }

    pub fn request_account_list(&self) -> Result<(), ComponentError> {
        self.plain("?GetAccountList@CMpay_Interface@Mpay@@QEAAXXZ")
    }
}
