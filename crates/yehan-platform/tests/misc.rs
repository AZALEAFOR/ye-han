//! URL allowlist, network probe timing, WebView2 / OS info, version resources.
//! Nothing here opens a URL, a window or a process.

use std::net::ToSocketAddrs;
use std::path::Path;
use std::time::{Duration, Instant};

use yehan_core::contract::{ChannelId, NetworkState};
use yehan_core::providers::closing_page;
use yehan_platform::*;

#[test]
fn url_allowlist() {
    assert!(is_allowed_url("https://id5.163.com/"));
    assert!(is_allowed_url("https://id5.163.com/index.html"));
    assert!(is_allowed_url(
        "https://go.microsoft.com/fwlink/p/?LinkId=2124703"
    ));
    assert!(is_allowed_url(
        "https://developer.microsoft.com/microsoft-edge/webview2/"
    ));
    assert!(is_allowed_url(
        "https://www.233leyuan.com/post-detail/2135918434438127616"
    ));
    // Every notice about the end of a channel can be opened.
    for page in ChannelId::ALL.into_iter().filter_map(closing_page) {
        assert!(is_allowed_url(page), "{page}");
    }
    for bad in [
        "",
        "https://www.233leyuan.com/",
        "https://www.233leyuan.com/post-detail/1",
        "http://id5.163.com/",
        "https://id5.163.com",
        "https://id5.163.com.evil.example/",
        "https://evil.example/?https://id5.163.com/",
        "https://go.microsoft.com/fwlink/p/?LinkId=21247030",
        "https://go.microsoft.com/fwlink/p/?LinkId=2124703&x=1",
        "file:///C:/Windows/System32/cmd.exe",
        "other-app://open",
        "https://id5.163.com/ \"--x\"",
        "https://id5.163.com/\nx",
    ] {
        assert!(!is_allowed_url(bad), "{bad}");
        assert!(
            matches!(open_allowed_url(bad), Err(PlatformError::UrlNotAllowed)),
            "{bad}"
        );
    }
}

#[test]
fn reveal_rejects_missing_folder() {
    assert!(reveal_in_explorer(Path::new(r"Z:\不存在 的目录")).is_err());
}

#[test]
fn installer_rejects_non_exe() {
    let tmp = tempfile::tempdir().unwrap();
    let f = tmp.path().join("夜函 安装.txt");
    std::fs::write(&f, b"x").unwrap();
    assert!(launch_installer(&f).is_err());
    assert!(launch_installer(&tmp.path().join("missing.exe")).is_err());
}

#[test]
fn network_probe_respects_timeout() {
    // Unresolvable name (RFC 6761 .invalid) → Offline, within the timeout.
    // Unless a proxy answers for every name (fake-ip mode of Clash and the like): there the
    // probe rightly finds something to connect to, and only the time limit can be checked.
    let any_name_resolves = ("yehan-probe.invalid", 443).to_socket_addrs().is_ok();
    let t0 = Instant::now();
    let s = probe_host("yehan-probe.invalid", 443, Duration::from_millis(1500));
    assert!(any_name_resolves || s == NetworkState::Offline, "{s:?}");
    assert!(
        t0.elapsed() < Duration::from_millis(2500),
        "{:?}",
        t0.elapsed()
    );

    // Closed local port → refused → Offline. (A non-routable address is not used:
    // transparent proxies / TUN adapters accept any TCP connect.)
    let port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let t0 = Instant::now();
    let s = probe_host("127.0.0.1", port, Duration::from_millis(800));
    assert_eq!(s, NetworkState::Offline);
    assert!(
        t0.elapsed() < Duration::from_millis(1800),
        "{:?}",
        t0.elapsed()
    );

    // Open local port → Online.
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    assert_eq!(
        probe_host("127.0.0.1", port, Duration::from_millis(800)),
        NetworkState::Online
    );

    // Real probe: either answer is fine, but it must respect the deadline.
    let t0 = Instant::now();
    let s = probe_network(Duration::from_secs(3));
    println!("probe_network: {s:?} in {:?}", t0.elapsed());
    assert_ne!(s, NetworkState::Unknown);
    assert!(t0.elapsed() < Duration::from_millis(4000));
}

#[test]
fn environment_info() {
    let os = os_description();
    println!("os: {os}");
    assert!(os.starts_with("Windows"));
    let wv = webview2_version();
    println!("webview2: {wv:?}");
    if let Some(v) = wv {
        assert_ne!(v, "0.0.0.0");
    }
}

#[test]
fn version_strings() {
    let v = exe_version_strings(Path::new(r"C:\Windows\System32\notepad.exe"))
        .expect("notepad version");
    println!("notepad: {v:?}");
    assert_eq!(v.company_name.as_deref(), Some("Microsoft Corporation"));
    assert!(v.product_name.is_some());
    assert!(exe_version_strings(Path::new(r"Z:\不存在.exe")).is_none());
    let tmp = tempfile::tempdir().unwrap();
    let f = tmp.path().join("空 文件.exe");
    std::fs::write(&f, b"").unwrap();
    assert!(exe_version_strings(&f).is_none());
}
