use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::platform::time::epoch_ms;

const EXPIRY_MS: u64 = 10_000;

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
const GROUP: std::net::Ipv4Addr = std::net::Ipv4Addr::new(224, 0, 2, 60);

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
const PORT: u16 = 4445;

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
const POLL: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub motd: String,
    pub address: String,
}

struct Seen {
    motd: String,
    last_seen_ms: u64,
}

#[derive(Default)]
struct Shared {
    generation: u64,
    running: bool,
    retry_after_ms: u64,
    stop: Option<Arc<AtomicBool>>,
    entries: BTreeMap<String, Seen>,
}

crate::util::global!(fn shared() -> Mutex<Shared>);

pub fn start() {
    let (generation, stop) = {
        let mut state = shared().lock().unwrap();
        if state.running || epoch_ms() < state.retry_after_ms {
            return;
        }
        state.generation += 1;
        let stop = Arc::new(AtomicBool::new(false));
        state.stop = Some(stop.clone());
        state.running = true;
        state.entries.clear();
        (state.generation, stop)
    };
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    crate::platform::executor::spawn_detached(run(generation, stop));
    #[cfg(any(target_arch = "wasm32", target_os = "android"))]
    let _ = (generation, stop);
}

pub fn stop() {
    let mut state = shared().lock().unwrap();
    state.generation += 1;
    state.running = false;
    state.retry_after_ms = 0;
    if let Some(stop) = state.stop.take() {
        stop.store(true, Ordering::Relaxed);
    }
    state.entries.clear();
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn finish(generation: u64) {
    let mut state = shared().lock().unwrap();
    if state.generation != generation {
        return;
    }
    state.generation += 1;
    state.running = false;
    state.stop = None;
    state.retry_after_ms = epoch_ms() + 2_000;
    state.entries.clear();
}

pub fn snapshot() -> Vec<Found> {
    let now = epoch_ms();
    let mut state = shared().lock().unwrap();
    prune(&mut state.entries, now);
    state
        .entries
        .iter()
        .map(|(address, seen)| Found {
            motd: seen.motd.clone(),
            address: address.clone(),
        })
        .collect()
}

fn prune(entries: &mut BTreeMap<String, Seen>, now_ms: u64) {
    entries.retain(|_, seen| now_ms.saturating_sub(seen.last_seen_ms) <= EXPIRY_MS);
}

#[allow(dead_code)]
fn record_into(entries: &mut BTreeMap<String, Seen>, motd: String, address: String, now_ms: u64) {
    prune(entries, now_ms);
    entries.insert(
        address,
        Seen {
            motd,
            last_seen_ms: now_ms,
        },
    );
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn record(generation: u64, motd: String, address: String) {
    let mut state = shared().lock().unwrap();
    if state.generation != generation {
        return;
    }
    record_into(&mut state.entries, motd, address, epoch_ms());
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
async fn run(generation: u64, stop: Arc<AtomicBool>) {
    let socket = match tokio::net::UdpSocket::bind((std::net::Ipv4Addr::UNSPECIFIED, PORT)).await {
        Ok(socket) => socket,
        Err(e) => {
            crate::log_warn_once!("lan", "multicast listen failed: {e}");
            finish(generation);
            return;
        }
    };
    if let Err(e) = socket.join_multicast_v4(GROUP, std::net::Ipv4Addr::UNSPECIFIED) {
        crate::log_warn_once!("lan", "multicast join failed: {e}");
        finish(generation);
        return;
    }
    let mut buf = [0u8; 2048];
    while !stop.load(Ordering::Relaxed) {
        match tokio::time::timeout(POLL, socket.recv_from(&mut buf)).await {
            Ok(Ok((n, _))) => {
                if let Some((motd, address)) = parse(&buf[..n]) {
                    record(generation, motd, address);
                }
            }
            Ok(Err(e)) => {
                crate::log_warn_once!("lan", "multicast receive failed: {e}");
                finish(generation);
                return;
            }
            Err(_) => {}
        }
    }
}

#[allow(dead_code)]
fn parse(payload: &[u8]) -> Option<(String, String)> {
    let text = String::from_utf8_lossy(payload);
    let motd = field(&text, "[MOTD]", "[/MOTD]")?;
    let address = field(&text, "[AD]", "[/AD]")?;
    if address.parse::<std::net::SocketAddr>().is_err() {
        return None;
    }
    Some((motd.to_string(), address.to_string()))
}

#[allow(dead_code)]
fn field<'a>(text: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let start = text.find(open)? + open.len();
    let end = text[start..].find(close)? + start;
    Some(text[start..end].trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_vanilla_broadcast() {
        let payload = b"[MOTD]My World[/MOTD][AD]192.168.1.5:25565[/AD]";
        assert_eq!(
            parse(payload),
            Some(("My World".to_string(), "192.168.1.5:25565".to_string()))
        );
    }

    #[test]
    fn rejects_a_broadcast_without_a_socket_address() {
        assert_eq!(parse(b"[MOTD]x[/MOTD][AD]192.168.1.5[/AD]"), None);
        assert_eq!(parse(b"[MOTD]x[/MOTD][AD]192.168.1.5:nope[/AD]"), None);
        assert_eq!(parse(b"[MOTD]x[/MOTD]"), None);
        assert_eq!(parse(b"[AD]192.168.1.5:25565[/AD]"), None);
        assert_eq!(parse(b"noise"), None);
    }

    #[test]
    fn a_blank_motd_still_parses() {
        let payload = b"[MOTD][/MOTD][AD]10.0.0.2:25565[/AD]";
        assert_eq!(
            parse(payload),
            Some((String::new(), "10.0.0.2:25565".to_string()))
        );
    }

    #[test]
    fn recording_the_same_address_refreshes_in_place() {
        let mut entries = BTreeMap::new();
        record_into(
            &mut entries,
            "old".to_string(),
            "10.0.0.2:25565".to_string(),
            1_000,
        );
        record_into(
            &mut entries,
            "new".to_string(),
            "10.0.0.2:25565".to_string(),
            2_000,
        );
        assert_eq!(entries.len(), 1);
        assert_eq!(entries["10.0.0.2:25565"].motd, "new");
        assert_eq!(entries["10.0.0.2:25565"].last_seen_ms, 2_000);
    }

    #[test]
    fn entries_expire_after_ten_seconds() {
        let mut entries = BTreeMap::new();
        record_into(
            &mut entries,
            "world".to_string(),
            "10.0.0.2:25565".to_string(),
            1_000,
        );
        prune(&mut entries, 11_000);
        assert_eq!(entries.len(), 1);
        prune(&mut entries, 11_001);
        assert!(entries.is_empty());
    }
}
