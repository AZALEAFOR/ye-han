use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{channel, Sender};

use serde::Deserialize;
use serde_json::json;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::core::{w, Interface, Result, BOOL, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{E_POINTER, E_UNEXPECTED, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmExtendFrameIntoClientArea;
use windows::Win32::Graphics::Gdi::{
    CreateSolidBrush, GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::{
    GetDpiForMonitor, GetDpiForWindow, SetThreadDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI,
};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::*;
use yehan_channels::cookies::Cookie;
use yehan_channels::host::{Event, Page, PageId, Reply, View, MAIN};

use super::{view, Message, Order};

/// Reads a file of the built frontend by its path, e.g. `login.html`.
pub type Assets = fn(&str) -> Option<Vec<u8>>;

/// Only `Assets` answer below this address; it never reaches the network.
const ORIGIN: &str = "https://login.yehan.invalid/";
const PAGE_CSP: &str = "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; font-src 'self'; connect-src 'none'; object-src 'none'; frame-src 'none'; base-uri 'none'; form-action 'none'";
/// Heights of the header and footer drawn by `login.html`, in CSS pixels (`--head` and
/// `--foot` in `login.css`).
const HEAD: u32 = 48;
const FOOT: u32 = 40;
/// Narrower than this the header and footer do not fit.
const MIN_WIDTH: u32 = 370;
/// Size of 夜函's own views.
const VIEW_SIZE: (u32, u32) = (460, 520);
/// Pages the site opens itself get ids above this.
const POPUPS: u32 = 1000;
/// `--ink` of the dark and the light theme.
const INK: (u8, u8, u8) = (11, 11, 13);
const PAPER: (u8, u8, u8) = (242, 242, 246);
const WM_LATER: u32 = WM_APP + 1;

pub struct WindowOptions {
    /// Folder of the browser's data for this account.
    pub data_dir: PathBuf,
    /// Screen position (physical pixels) to centre on.
    pub center: (i32, i32),
    /// In the colours of the light theme.
    pub light: bool,
    /// Name of the channel for title and header.
    pub channel: String,
    pub assets: Assets,
}

pub enum Signal {
    /// The window is on screen for the first time.
    Shown,
    /// The player closed it. The browser has already let go of its files.
    Closed,
    /// The player wants to scan with the phone instead.
    Scan,
}

#[derive(Clone)]
struct Web {
    id: PageId,
    controller: ICoreWebView2Controller,
    view: ICoreWebView2,
}

type Later = Box<dyn FnOnce(&Rc<Inner>)>;

struct Inner {
    hwnd: Cell<HWND>,
    options: WindowOptions,
    signal: Box<dyn Fn(Signal)>,
    events: Sender<Message>,
    env: RefCell<Option<ICoreWebView2Environment>>,
    shell: RefCell<Option<Web>>,
    shell_ready: Cell<bool>,
    /// Messages for the header page while it is still loading.
    waiting: RefCell<Vec<String>>,
    /// The channel's pages, the topmost last.
    pages: RefCell<Vec<Web>>,
    /// How the current pages were asked for.
    page: RefCell<Option<Page>>,
    popups: Cell<u32>,
    size: Cell<(u32, u32)>,
    turn: Cell<u32>,
    shown: Cell<bool>,
    later: RefCell<Vec<Later>>,
}

/// Everything here belongs to the thread that created it.
pub struct Window(Rc<Inner>);

/// Messages of `login.html`.
#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
enum FromShell {
    Ready,
    Reply {
        action: String,
        values: Vec<(String, String)>,
    },
    Drag,
    Minimize,
    Close,
    Scan,
    Back,
}

fn take(p: PWSTR) -> String {
    webview2_com::take_pwstr(p)
}

/// Run an asynchronous call of the browser and keep the message loop alive meanwhile.
fn wait<T: 'static>(start: impl FnOnce(Sender<Result<T>>) -> Result<()>) -> Result<T> {
    let (tx, rx) = channel();
    start(tx)?;
    webview2_com::wait_with_pump(rx).map_err(|_| windows::core::Error::from(E_UNEXPECTED))?
}

impl Window {
    /// Nothing is created before the first `Show` or `Browse`.
    pub fn new(
        options: WindowOptions,
        events: Sender<Message>,
        signal: impl Fn(Signal) + 'static,
    ) -> Self {
        // SAFETY: plain per-thread settings.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        Window(Rc::new(Inner {
            hwnd: Cell::default(),
            options,
            signal: Box::new(signal),
            events,
            env: RefCell::default(),
            shell: RefCell::default(),
            shell_ready: Cell::default(),
            waiting: RefCell::default(),
            pages: RefCell::default(),
            page: RefCell::default(),
            popups: Cell::default(),
            size: Cell::new(VIEW_SIZE),
            turn: Cell::default(),
            shown: Cell::default(),
            later: RefCell::default(),
        }))
    }

    pub fn handle(&self, order: Order) {
        let w = &self.0;
        let result = match order {
            Order::Show(turn, view) => {
                w.turn.set(turn);
                w.show(&view)
            }
            Order::Browse(turn, page) => {
                w.turn.set(turn);
                w.browse(page)
            }
            Order::Navigate(url) => w.page(MAIN).map_or(Ok(()), |p| go(&p.view, &url)),
            Order::Open(id, url) => w.add_page(id).and_then(|p| go(&p.view, &url)),
            Order::Close(id) => {
                w.close_page(id);
                Ok(())
            }
            Order::Run(id, script, tx) => w.run(id, &script, tx),
            Order::Cookies(url, tx) => w.cookies(&url, tx),
            Order::Clear => w.clear(),
            Order::Toast(text) => {
                w.tell(json!({ "t": "toast", "text": text }));
                Ok(())
            }
            Order::Finish => {
                w.finish();
                Ok(())
            }
            Order::Front => {
                w.front();
                Ok(())
            }
        };
        if let Err(e) = result {
            let _ = w.events.send(Message::Broken(e.code().0));
        }
    }
}

fn go(view: &ICoreWebView2, url: &str) -> Result<()> {
    // SAFETY: the string outlives the call.
    unsafe { view.Navigate(&HSTRING::from(url)) }
}

/// QQ sometimes returns to `http://auth://tauth.qq.com/…`, which arrives here as
/// `http://auth//tauth.qq.com/…`.
fn repaired(url: &str) -> Option<String> {
    let rest = url.strip_prefix("http://auth//")?;
    Some(format!("auth://{rest}"))
}

enum Verdict {
    Allow,
    /// Goes to the channel's phone app: tell the adapter this address instead.
    App(String),
    Block,
}

fn judge(url: &str, schemes: &[&str]) -> Verdict {
    if let Some(app) = repaired(url).filter(|_| schemes.contains(&"auth")) {
        return Verdict::App(app);
    }
    let scheme = url.split(':').next().unwrap_or("").to_ascii_lowercase();
    match scheme.as_str() {
        "http" | "https" | "about" | "blob" | "data" => Verdict::Allow,
        s if schemes.contains(&s) => Verdict::App(url.to_owned()),
        // Other schemes would start programs on this computer.
        _ => Verdict::Block,
    }
}

impl Inner {
    fn emit(&self, event: Event) {
        let _ = self.events.send(Message::Event(self.turn.get(), event));
    }

    fn page(&self, id: PageId) -> Option<Web> {
        self.pages.borrow().iter().find(|p| p.id == id).cloned()
    }

    /// Run something once the current browser callback has returned: the browser must
    /// not be asked to create or close views from inside one.
    fn later(&self, job: impl FnOnce(&Rc<Inner>) + 'static) {
        self.later.borrow_mut().push(Box::new(job));
        // SAFETY: posting to our own window.
        let _ = unsafe { PostMessageW(Some(self.hwnd.get()), WM_LATER, WPARAM(0), LPARAM(0)) };
    }

    // ───────────── window ─────────────

    /// Shown until the page has painted.
    fn ground(&self) -> (u8, u8, u8) {
        if self.options.light {
            PAPER
        } else {
            INK
        }
    }

    fn scale(&self) -> f64 {
        // SAFETY: our own window.
        f64::from(unsafe { GetDpiForWindow(self.hwnd.get()) }.max(96)) / 96.0
    }

    fn open(self: &Rc<Self>) -> Result<()> {
        if !self.hwnd.get().is_invalid() {
            return Ok(());
        }
        // SAFETY: standard window creation; the pointer stored in the window is a leaked
        // `Rc`, so it stays valid as long as messages can arrive.
        unsafe {
            let module = GetModuleHandleW(None)?;
            let icon = LoadIconW(Some(module.into()), PCWSTR(32512 as *const u16));
            let (r, g, b) = self.ground();
            let ink = u32::from_le_bytes([r, g, b, 0]);
            let class = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: module.into(),
                hIcon: icon.unwrap_or_default(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                hbrBackground: CreateSolidBrush(windows::Win32::Foundation::COLORREF(ink)),
                lpszClassName: w!("YEHAN_LOGIN"),
                ..Default::default()
            };
            RegisterClassW(&class);
            let title = format!("{}登录 · 夜函", self.options.channel);
            let hwnd = CreateWindowExW(
                WS_EX_APPWINDOW,
                w!("YEHAN_LOGIN"),
                &HSTRING::from(title),
                WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN,
                self.options.center.0,
                self.options.center.1,
                1,
                1,
                None,
                None,
                Some(module.into()),
                None,
            )?;
            self.hwnd.set(hwnd);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Rc::into_raw(self.clone()) as isize);
            // Keeps the shadow of a normal window although the frame is drawn by us.
            let line = MARGINS {
                cyTopHeight: 1,
                ..Default::default()
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &line);
        }
        self.resize(self.size.get(), true);
        Ok(())
    }

    /// Size of the area below the header, in CSS pixels.
    fn resize(&self, size: (u32, u32), recenter: bool) {
        self.size.set(size);
        let hwnd = self.hwnd.get();
        // SAFETY: plain window calls with local out parameters.
        unsafe {
            let mut now = RECT::default();
            let _ = GetWindowRect(hwnd, &mut now);
            let middle = if recenter {
                self.options.center
            } else {
                ((now.left + now.right) / 2, (now.top + now.bottom) / 2)
            };
            let point = windows::Win32::Foundation::POINT {
                x: middle.0,
                y: middle.1,
            };
            let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let _ = GetMonitorInfoW(monitor, &mut info);
            let (mut dpi, mut same) = (96, 96);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
            let (x, y, width, height) = placed(middle, size, dpi, info.rcWork);
            let _ = SetWindowPos(
                hwnd,
                None,
                x,
                y,
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
        self.layout();
    }

    fn layout(&self) {
        let mut area = RECT::default();
        // SAFETY: our own window and views.
        unsafe {
            let _ = GetClientRect(self.hwnd.get(), &mut area);
            if let Some(shell) = self.shell.borrow().as_ref() {
                let _ = shell.controller.SetBounds(area);
            }
            let px = |css: u32| (f64::from(css) * self.scale()).round() as i32;
            // One pixel of the frame stays visible around the page.
            let below = RECT {
                left: area.left + 1,
                top: area.top + px(HEAD),
                right: area.right - 1,
                bottom: area.bottom - px(FOOT),
            };
            for page in self.pages.borrow().iter() {
                let _ = page.controller.SetBounds(below);
            }
        }
    }

    fn appear(&self) {
        if self.shown.replace(true) {
            return;
        }
        // SAFETY: our own window.
        unsafe {
            let _ = ShowWindow(self.hwnd.get(), SW_SHOW);
            let _ = SetForegroundWindow(self.hwnd.get());
        }
        self.focus();
        (self.signal)(Signal::Shown);
    }

    fn front(&self) {
        if !self.shown.get() {
            return;
        }
        // SAFETY: our own window.
        unsafe {
            if IsIconic(self.hwnd.get()).as_bool() {
                let _ = ShowWindow(self.hwnd.get(), SW_RESTORE);
            }
            let _ = SetForegroundWindow(self.hwnd.get());
        }
        self.focus();
    }

    /// Keyboard input goes to the topmost content.
    fn focus(&self) {
        let top = self.pages.borrow().last().cloned();
        let top = top.or_else(|| self.shell.borrow().clone());
        if let Some(web) = top {
            // SAFETY: live controller.
            let _ = unsafe {
                web.controller
                    .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)
            };
        }
    }

    fn finish(&self) {
        // SAFETY: our own window.
        unsafe {
            let _ = ShowWindow(self.hwnd.get(), SW_HIDE);
        }
        self.shown.set(false);
        self.release();
    }

    /// Close every view; the browser ends and frees its data folder.
    fn release(&self) {
        let pages = std::mem::take(&mut *self.pages.borrow_mut());
        let shell = self.shell.borrow_mut().take();
        for web in pages.into_iter().chain(shell) {
            // SAFETY: live controller, not used afterwards.
            let _ = unsafe { web.controller.Close() };
        }
        self.shell_ready.set(false);
        self.waiting.borrow_mut().clear();
        self.env.borrow_mut().take();
    }

    // ───────────── browser ─────────────

    fn environment(&self) -> Result<ICoreWebView2Environment> {
        if let Some(env) = self.env.borrow().as_ref() {
            return Ok(env.clone());
        }
        let _ = std::fs::create_dir_all(&self.options.data_dir);
        let folder = HSTRING::from(self.options.data_dir.as_os_str());
        let options = CoreWebView2EnvironmentOptions::default();
        // SAFETY: setters of an object that is not shared yet.
        unsafe {
            options.set_language("zh-CN".to_owned());
            options.set_additional_browser_arguments(
                "--disable-features=msWebOOUI,msPdfOOUI".to_owned(),
            );
        }
        let env = wait(|tx| {
            let done = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
                move |code, env| {
                    let env = code.and_then(|()| env.ok_or_else(|| E_POINTER.into()));
                    let _ = tx.send(env);
                    Ok(())
                },
            ));
            let options = ICoreWebView2EnvironmentOptions::from(options);
            // SAFETY: strings and options outlive the call.
            unsafe {
                CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &folder, &options, &done)
            }
        })?;
        *self.env.borrow_mut() = Some(env.clone());
        Ok(env)
    }

    fn create(&self, id: PageId, private: bool, back: (u8, u8, u8)) -> Result<Web> {
        let env = self.environment()?;
        let hwnd = self.hwnd.get();
        let before = children(hwnd);
        let controller = wait(|tx| {
            let done = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
                move |code, controller| {
                    let c = code.and_then(|()| controller.ok_or_else(|| E_POINTER.into()));
                    let _ = tx.send(c);
                    Ok(())
                },
            ));
            // SAFETY: our own window; objects are used on their own thread.
            unsafe {
                let env: ICoreWebView2Environment10 = env.cast()?;
                let options = env.CreateCoreWebView2ControllerOptions()?;
                options.SetIsInPrivateModeEnabled(private)?;
                env.CreateCoreWebView2ControllerWithOptions(hwnd, &options, &done)
            }
        })?;
        // SAFETY: as above.
        unsafe {
            let view = controller.CoreWebView2()?;
            let settings = view.Settings()?;
            settings.SetAreDevToolsEnabled(false)?;
            settings.SetAreHostObjectsAllowed(false)?;
            settings.SetIsStatusBarEnabled(false)?;
            if let Ok(s) = settings.cast::<ICoreWebView2Settings4>() {
                s.SetIsPasswordAutosaveEnabled(false)?;
                s.SetIsGeneralAutofillEnabled(false)?;
            }
            if let Ok(c) = controller.cast::<ICoreWebView2Controller2>() {
                let (r, g, b) = back;
                c.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                    A: 255,
                    R: r,
                    G: g,
                    B: b,
                })?;
            }
            // The browser puts new views behind the older ones and, as long as the parent is
            // hidden, does not show them.
            controller.SetIsVisible(true)?;
            let window = children(hwnd).into_iter().find(|w| !before.contains(w));
            let window = window.ok_or(E_UNEXPECTED)?;
            let keep = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            SetWindowPos(window, Some(HWND_TOP), 0, 0, 0, 0, keep)?;
            Ok(Web {
                id,
                controller,
                view,
            })
        }
    }

    // ───────────── header and views ─────────────

    fn tell(&self, message: serde_json::Value) {
        let text = message.to_string();
        if !self.shell_ready.get() {
            self.waiting.borrow_mut().push(text);
            return;
        }
        if let Some(shell) = self.shell.borrow().as_ref() {
            // SAFETY: the string outlives the call.
            let _ = unsafe { shell.view.PostWebMessageAsJson(&HSTRING::from(text)) };
        }
    }

    fn ensure_shell(self: &Rc<Self>) -> Result<()> {
        self.open()?;
        if self.shell.borrow().is_some() {
            return Ok(());
        }
        let shell = self.create(PageId(u32::MAX), false, self.ground())?;
        let mut token = 0i64;
        // SAFETY: handlers hold weak references and run on this thread.
        unsafe {
            let settings = shell.view.Settings()?;
            settings.SetAreDefaultContextMenusEnabled(false)?;
            settings.SetIsZoomControlEnabled(false)?;
            shell.view.AddWebResourceRequestedFilter(
                &HSTRING::from(format!("{ORIGIN}*")),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            )?;
            let env = self.environment()?;
            let assets = self.options.assets;
            shell.view.add_WebResourceRequested(
                &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                    args.map_or(Ok(()), |args| serve(&env, assets, &args))
                })),
                &mut token,
            )?;
            shell.view.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(|_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    args.SetCancel(!take(uri).starts_with(ORIGIN))
                })),
                &mut token,
            )?;
            let me = Rc::downgrade(self);
            shell.view.add_WebMessageReceived(
                &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                    let (Some(me), Some(args)) = (me.upgrade(), args) else {
                        return Ok(());
                    };
                    let mut text = PWSTR::null();
                    args.WebMessageAsJson(&mut text)?;
                    if let Ok(message) = serde_json::from_str(&take(text)) {
                        me.shell_says(message);
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            self.watch_process(&shell)?;
        }
        *self.shell.borrow_mut() = Some(shell.clone());
        self.layout();
        let theme = if self.options.light { "light" } else { "dark" };
        go(&shell.view, &format!("{ORIGIN}login.html?theme={theme}"))
    }

    fn watch_process(self: &Rc<Self>, web: &Web) -> Result<()> {
        let me = Rc::downgrade(self);
        let mut token = 0i64;
        // SAFETY: as in `ensure_shell`.
        unsafe {
            web.view.add_ProcessFailed(
                &ProcessFailedEventHandler::create(Box::new(move |_, args| {
                    let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                    if let Some(args) = args {
                        args.ProcessFailedKind(&mut kind)?;
                    }
                    let fatal = [
                        COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
                        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
                    ];
                    if let (Some(me), true) = (me.upgrade(), fatal.contains(&kind)) {
                        let _ = me.events.send(Message::Broken(-100 - kind.0));
                    }
                    Ok(())
                })),
                &mut token,
            )
        }
    }

    fn shell_says(self: &Rc<Self>, message: FromShell) {
        match message {
            FromShell::Ready => {
                self.shell_ready.set(true);
                self.tell(json!({ "t": "init", "channel": self.options.channel }));
                for text in std::mem::take(&mut *self.waiting.borrow_mut()) {
                    if let Some(shell) = self.shell.borrow().as_ref() {
                        // SAFETY: the string outlives the call.
                        let _ = unsafe { shell.view.PostWebMessageAsJson(&HSTRING::from(text)) };
                    }
                }
                self.appear();
            }
            FromShell::Reply { action, values } => {
                self.emit(Event::Reply(Reply { action, values }))
            }
            // SAFETY: the usual way to let Windows move a window without a title bar.
            FromShell::Drag => unsafe {
                let _ = ReleaseCapture();
                let _ = PostMessageW(
                    Some(self.hwnd.get()),
                    WM_NCLBUTTONDOWN,
                    WPARAM(HTCAPTION as usize),
                    LPARAM(0),
                );
            },
            // SAFETY: our own window.
            FromShell::Minimize => unsafe {
                let _ = ShowWindow(self.hwnd.get(), SW_MINIMIZE);
            },
            FromShell::Close => self.later(|me| me.leave(Signal::Closed)),
            FromShell::Scan => self.later(|me| me.leave(Signal::Scan)),
            FromShell::Back => self.later(|me| me.back()),
        }
    }

    /// The player is done with this window.
    fn leave(&self, why: Signal) {
        self.finish();
        let _ = self.events.send(Message::Closed);
        (self.signal)(why);
    }

    fn back(self: &Rc<Self>) {
        let Some(top) = self.pages.borrow().last().cloned() else {
            return;
        };
        if top.id != MAIN {
            self.close_page(top.id);
            self.emit(Event::PageClosed { page: top.id });
            return;
        }
        let mut can = BOOL::default();
        // SAFETY: live view.
        unsafe {
            if top.view.CanGoBack(&mut can).is_ok() && can.as_bool() {
                let _ = top.view.GoBack();
            }
        }
    }

    fn show(self: &Rc<Self>, view: &View) -> Result<()> {
        self.ensure_shell()?;
        self.close_pages();
        if self.size.get() != VIEW_SIZE {
            self.resize(VIEW_SIZE, false);
        }
        self.tell(json!({ "t": "view", "view": view::to_json(view) }));
        self.focus();
        Ok(())
    }

    // ───────────── the channel's pages ─────────────

    fn browse(self: &Rc<Self>, page: Page) -> Result<()> {
        self.ensure_shell()?;
        self.close_pages();
        self.resize(page.size, false);
        let links: Vec<_> = page
            .links
            .iter()
            .map(|(action, label)| json!({ "action": action, "label": label }))
            .collect();
        self.tell(json!({ "t": "view", "view": { "kind": "page", "links": links } }));
        let url = page.url.clone();
        *self.page.borrow_mut() = Some(page);
        let main = self.add_page(MAIN)?;
        go(&main.view, &url)
    }

    fn close_pages(&self) {
        let pages = std::mem::take(&mut *self.pages.borrow_mut());
        for page in pages {
            // SAFETY: live controller, not used afterwards.
            let _ = unsafe { page.controller.Close() };
        }
        self.page.borrow_mut().take();
    }

    fn close_page(&self, id: PageId) {
        let mut pages = self.pages.borrow_mut();
        let Some(at) = pages.iter().position(|p| p.id == id && id != MAIN) else {
            return;
        };
        let page = pages.remove(at);
        drop(pages);
        // SAFETY: live controller, not used afterwards.
        let _ = unsafe { page.controller.Close() };
        self.announce();
        self.focus();
    }

    /// The line below the header; pages inside a page do not count.
    fn loading(&self, top: bool, on: bool) {
        if top {
            self.tell(json!({ "t": "loading", "on": on }));
        }
    }

    /// Tell the header which site is on top.
    fn announce(&self) {
        let top = self.pages.borrow().last().cloned();
        let Some(top) = top else { return };
        let mut can = BOOL::default();
        // SAFETY: live view.
        let url = unsafe {
            let _ = top.view.CanGoBack(&mut can);
            address(&top.view)
        };
        let secure = url.starts_with("https://");
        let host = url.split("://").nth(1).unwrap_or("");
        let host = host.split(['/', '?', '#']).next().unwrap_or("");
        let back = top.id != MAIN || can.as_bool();
        self.tell(json!({ "t": "address", "host": host, "secure": secure, "back": back }));
    }

    fn add_page(self: &Rc<Self>, id: PageId) -> Result<Web> {
        let Some(page) = self.page.borrow().clone() else {
            return Err(E_UNEXPECTED.into());
        };
        let web = self.create(id, !page.keep_cookies, (255, 255, 255))?;
        // SAFETY: handlers hold weak references and run on this thread.
        unsafe {
            if let Some(agent) = &page.user_agent {
                let settings: ICoreWebView2Settings2 = web.view.Settings()?.cast()?;
                settings.SetUserAgent(&HSTRING::from(agent.as_str()))?;
            }
            for script in &page.scripts {
                let script = HSTRING::from(script.as_str());
                let view = web.view.clone();
                wait(|tx| {
                    let done = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(
                        Box::new(move |code, _| {
                            let _ = tx.send(code);
                            Ok(())
                        }),
                    );
                    view.AddScriptToExecuteOnDocumentCreated(&script, &done)
                })?;
            }
            self.attach(&web, Rc::new(page.schemes))?;
            self.watch_process(&web)?;
        }
        self.pages.borrow_mut().push(web.clone());
        self.layout();
        self.focus();
        Ok(web)
    }

    unsafe fn attach(self: &Rc<Self>, web: &Web, schemes: Rc<Vec<&'static str>>) -> Result<()> {
        let (id, view) = (web.id, &web.view);
        let mut token = 0i64;

        let gate = |me: std::rc::Weak<Inner>, schemes: Rc<Vec<&'static str>>, top: bool| {
            NavigationStartingEventHandler::create(Box::new(move |_, args| {
                let (Some(me), Some(args)) = (me.upgrade(), args) else {
                    return Ok(());
                };
                let mut uri = PWSTR::null();
                args.Uri(&mut uri)?;
                match judge(&take(uri), &schemes) {
                    Verdict::Allow => me.loading(top, true),
                    Verdict::Block => args.SetCancel(true)?,
                    Verdict::App(url) => {
                        args.SetCancel(true)?;
                        me.emit(Event::Scheme { page: id, url });
                    }
                }
                Ok(())
            }))
        };
        let me = || Rc::downgrade(self);
        view.add_NavigationStarting(&gate(me(), schemes.clone(), true), &mut token)?;
        view.add_FrameNavigationStarting(&gate(me(), schemes, false), &mut token)?;

        let weak = me();
        view.add_SourceChanged(
            &SourceChangedEventHandler::create(Box::new(move |view, _| {
                if let (Some(me), Some(view)) = (weak.upgrade(), view) {
                    let url = address(&view);
                    me.emit(Event::Url { page: id, url });
                    me.announce();
                }
                Ok(())
            })),
            &mut token,
        )?;
        let weak = me();
        view.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |view, args| {
                if let (Some(me), Some(view), Some(args)) = (weak.upgrade(), view, args) {
                    let mut ok = BOOL::default();
                    args.IsSuccess(&mut ok)?;
                    me.emit(Event::Loaded {
                        page: id,
                        url: address(&view),
                        ok: ok.as_bool(),
                    });
                    me.loading(true, false);
                    me.announce();
                }
                Ok(())
            })),
            &mut token,
        )?;
        let weak = me();
        view.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                let (Some(me), Some(args)) = (weak.upgrade(), args) else {
                    return Ok(());
                };
                let mut source = PWSTR::null();
                args.Source(&mut source)?;
                let url = take(source);
                let mut text = PWSTR::null();
                if args.TryGetWebMessageAsString(&mut text).is_ok() {
                    let text = take(text);
                    me.emit(Event::Message {
                        page: id,
                        url,
                        text,
                    });
                }
                Ok(())
            })),
            &mut token,
        )?;
        let weak = me();
        view.add_WindowCloseRequested(
            &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                if let (Some(me), true) = (weak.upgrade(), id != MAIN) {
                    me.later(move |me| {
                        me.close_page(id);
                        me.emit(Event::PageClosed { page: id });
                    });
                }
                Ok(())
            })),
            &mut token,
        )?;
        let weak = me();
        view.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                let (Some(me), Some(args)) = (weak.upgrade(), args) else {
                    return Ok(());
                };
                args.SetHandled(true)?;
                let deferral = args.GetDeferral()?;
                me.later(move |me| {
                    me.popups.set(me.popups.get() + 1);
                    if let Ok(new) = me.add_page(PageId(POPUPS + me.popups.get())) {
                        let _ = args.SetNewWindow(&new.view);
                    }
                    let _ = deferral.Complete();
                });
                Ok(())
            })),
            &mut token,
        )?;
        view.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_, args| {
                args.map_or(Ok(()), |a| a.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY))
            })),
            &mut token,
        )?;
        if let Ok(view) = view.cast::<ICoreWebView2_4>() {
            view.add_DownloadStarting(
                &DownloadStartingEventHandler::create(Box::new(|_, args| {
                    args.map_or(Ok(()), |a| a.SetCancel(true))
                })),
                &mut token,
            )?;
        }
        if let Ok(view) = view.cast::<ICoreWebView2_18>() {
            view.add_LaunchingExternalUriScheme(
                &LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, args| {
                    args.map_or(Ok(()), |a| a.SetCancel(true))
                })),
                &mut token,
            )?;
        }
        Ok(())
    }

    fn run(
        &self,
        id: PageId,
        script: &str,
        tx: std::sync::mpsc::SyncSender<Option<String>>,
    ) -> Result<()> {
        let Some(page) = self.page(id) else {
            let _ = tx.try_send(None);
            return Ok(());
        };
        let done = ExecuteScriptCompletedHandler::create(Box::new(move |code, json| {
            let _ = tx.try_send(code.is_ok().then_some(json));
            Ok(())
        }));
        // SAFETY: the string outlives the call.
        unsafe { page.view.ExecuteScript(&HSTRING::from(script), &done) }
    }

    fn cookies(
        &self,
        url: &str,
        tx: std::sync::mpsc::SyncSender<Option<Vec<Cookie>>>,
    ) -> Result<()> {
        let Some(page) = self.page(MAIN) else {
            let _ = tx.try_send(None);
            return Ok(());
        };
        // SAFETY: the objects are only used on this thread.
        unsafe {
            let done = GetCookiesCompletedHandler::create(Box::new(move |code, list| {
                let cookies = code.and_then(|()| list.map_or(Ok(Vec::new()), |l| read(&l)));
                let _ = tx.try_send(cookies.ok());
                Ok(())
            }));
            let view: ICoreWebView2_2 = page.view.cast()?;
            view.CookieManager()?.GetCookies(&HSTRING::from(url), &done)
        }
    }

    fn clear(&self) -> Result<()> {
        let Some(page) = self.page(MAIN) else {
            return Ok(());
        };
        // SAFETY: live view.
        unsafe {
            let view: ICoreWebView2_13 = page.view.cast()?;
            let profile: ICoreWebView2Profile2 = view.Profile()?.cast()?;
            wait(|tx| {
                let done = ClearBrowsingDataCompletedHandler::create(Box::new(move |code| {
                    let _ = tx.send(code);
                    Ok(())
                }));
                profile.ClearBrowsingDataAll(&done)
            })
        }
    }
}

fn children(parent: HWND) -> Vec<HWND> {
    // SAFETY: walks the direct children of our own window.
    unsafe {
        let first = GetWindow(parent, GW_CHILD).ok();
        std::iter::successors(first, |w| GetWindow(*w, GW_HWNDNEXT).ok()).collect()
    }
}

/// Position and size in physical pixels: centred, but always inside the work area.
fn placed(middle: (i32, i32), size: (u32, u32), dpi: u32, work: RECT) -> (i32, i32, i32, i32) {
    let px = |css: u32| (f64::from(css) * f64::from(dpi) / 96.0).round() as i32;
    let (max_w, max_h) = (work.right - work.left, work.bottom - work.top);
    // Two pixels more for the frame left and right of the page.
    let width = (px(size.0.max(MIN_WIDTH)) + 2).min(max_w);
    let height = px(HEAD + size.1 + FOOT).min(max_h);
    let x = (middle.0 - width / 2).clamp(work.left, work.right - width);
    let y = (middle.1 - height / 2).clamp(work.top, work.bottom - height);
    (x, y, width, height)
}

fn address(view: &ICoreWebView2) -> String {
    let mut url = PWSTR::null();
    // SAFETY: live view, local out parameter.
    match unsafe { view.Source(&mut url) } {
        Ok(()) => take(url),
        Err(_) => String::new(),
    }
}

unsafe fn read(list: &ICoreWebView2CookieList) -> Result<Vec<Cookie>> {
    let mut count = 0;
    list.Count(&mut count)?;
    (0..count)
        .map(|i| {
            let c = list.GetValueAtIndex(i)?;
            let get = |f: &dyn Fn(*mut PWSTR) -> Result<()>| {
                let mut p = PWSTR::null();
                f(&mut p).map(|()| take(p))
            };
            let domain = get(&|p| c.Domain(p))?;
            let (mut secure, mut session) = (BOOL::default(), BOOL::default());
            let mut expires = 0f64;
            c.IsSecure(&mut secure)?;
            c.IsSession(&mut session)?;
            c.Expires(&mut expires)?;
            Ok(Cookie {
                name: get(&|p| c.Name(p))?,
                value: get(&|p| c.Value(p))?,
                host_only: !domain.starts_with('.'),
                domain: domain.trim_start_matches('.').to_ascii_lowercase(),
                path: get(&|p| c.Path(p))?,
                secure: secure.as_bool(),
                expires: (!session.as_bool()).then_some(expires as i64),
            })
        })
        .collect()
}

/// Answer a request of `login.html` from the program file.
fn serve(
    env: &ICoreWebView2Environment,
    assets: Assets,
    args: &ICoreWebView2WebResourceRequestedEventArgs,
) -> Result<()> {
    // SAFETY: called by the browser on its thread with live arguments.
    unsafe {
        let mut uri = PWSTR::null();
        args.Request()?.Uri(&mut uri)?;
        let uri = take(uri);
        let path = uri.strip_prefix(ORIGIN).unwrap_or("");
        let path = path.split(['?', '#']).next().unwrap_or("");
        let kind = match path.rsplit('.').next() {
            Some("html") => "text/html; charset=utf-8",
            Some("js") => "text/javascript",
            Some("css") => "text/css",
            Some("woff2") => "font/woff2",
            Some("svg") => "image/svg+xml",
            Some("webp") => "image/webp",
            _ => "application/octet-stream",
        };
        let body = assets(path);
        let status = if body.is_some() { 200 } else { 404 };
        let stream = SHCreateMemStream(Some(&body.unwrap_or_default()));
        let headers = format!(
            "Content-Type: {kind}\r\nContent-Security-Policy: {PAGE_CSP}\r\nX-Content-Type-Options: nosniff"
        );
        let answer = env.CreateWebResourceResponse(
            stream.as_ref(),
            status,
            w!("OK"),
            &HSTRING::from(headers),
        )?;
        args.SetResponse(&answer)
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let pointer = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Inner;
    if pointer.is_null() {
        return DefWindowProcW(hwnd, message, wparam, lparam);
    }
    // Our own count, so that nothing disappears while a message is handled.
    Rc::increment_strong_count(pointer);
    let me = Rc::from_raw(pointer);
    match message {
        // The whole window is ours to draw.
        WM_NCCALCSIZE if wparam.0 != 0 => LRESULT(0),
        WM_LATER => {
            let jobs = std::mem::take(&mut *me.later.borrow_mut());
            for job in jobs {
                job(&me);
            }
            LRESULT(0)
        }
        // Alt+F4 and "close" of the taskbar.
        WM_CLOSE => {
            me.later(|me| me.leave(Signal::Closed));
            LRESULT(0)
        }
        WM_SETFOCUS => {
            me.focus();
            LRESULT(0)
        }
        WM_SIZE => {
            if wparam.0 as u32 != SIZE_MINIMIZED {
                me.layout();
            }
            LRESULT(0)
        }
        WM_MOVE => {
            let webs = me.pages.borrow().clone();
            for web in webs.iter().chain(me.shell.borrow().iter()) {
                let _ = web.controller.NotifyParentWindowPositionChanged();
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let to = &*(lparam.0 as *const RECT);
            let _ = SetWindowPos(
                hwnd,
                None,
                to.left,
                to.top,
                to.right - to.left,
                to.bottom - to.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            me.layout();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verdict(url: &str) -> &'static str {
        match judge(url, &["auth"]) {
            Verdict::Allow => "allow",
            Verdict::Block => "block",
            Verdict::App(u) if u == "auth://tauth.qq.com/?#a=1" => "app",
            Verdict::App(_) => "other app",
        }
    }

    #[test]
    fn only_web_pages_and_the_channels_app_may_be_opened() {
        assert_eq!(verdict("https://a/"), "allow");
        assert_eq!(verdict("about:blank"), "allow");
        assert_eq!(verdict("auth://tauth.qq.com/?#a=1"), "app");
        assert_eq!(verdict("http://auth//tauth.qq.com/?#a=1"), "app");
        assert_eq!(verdict("weixin://x"), "block");
        assert_eq!(verdict("ms-settings:"), "block");
        assert_eq!(verdict("file:///c:/"), "block");
        assert!(matches!(judge("auth://x", &[]), Verdict::Block));
    }

    #[test]
    fn stays_inside_the_work_area() {
        let work = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        assert_eq!(
            placed((960, 520), (480, 680), 96, work),
            (719, 136, 482, 768)
        );
        assert_eq!(placed((0, 0), (480, 680), 96, work), (0, 0, 482, 768));
        // 150 %: too high for the screen, so it gets what there is.
        assert_eq!(
            placed((1900, 900), (480, 680), 144, work),
            (1198, 0, 722, 1040)
        );
    }
}
