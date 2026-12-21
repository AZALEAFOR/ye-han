//! Reachability probe of the NetEase update host, bounded by a deadline.

use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use yehan_core::contract::NetworkState;

pub const PROBE_HOST: &str = "h55.update.netease.com";
pub const PROBE_PORT: u16 = 443;

/// Resolve + connect within `timeout` in total. DNS runs on a helper thread so a
/// slow resolver cannot hold the caller past the deadline (the helper finishes
/// on its own; it holds no resources besides the resolver call).
pub fn probe(host: &str, port: u16, timeout: Duration) -> NetworkState {
    let deadline = Instant::now() + timeout;
    let (tx, rx) = mpsc::channel::<Vec<SocketAddr>>();
    let target = format!("{host}:{port}");
    let spawned = std::thread::Builder::new()
        .name("yehan-dns".into())
        .spawn(move || {
            let addrs = target
                .to_socket_addrs()
                .map(|a| a.collect())
                .unwrap_or_default();
            let _ = tx.send(addrs);
        });
    if spawned.is_err() {
        return NetworkState::Unknown;
    }
    let Ok(addrs) = rx.recv_timeout(timeout) else {
        return NetworkState::Offline;
    };
    for addr in addrs {
        let left = deadline.saturating_duration_since(Instant::now());
        if left < Duration::from_millis(10) {
            break;
        }
        if TcpStream::connect_timeout(&addr, left).is_ok() {
            return NetworkState::Online;
        }
    }
    NetworkState::Offline
}
