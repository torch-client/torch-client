use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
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
    entries: Vec<(String, Seen)>,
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
    crate::platform::executor::spawn_detached(run(generation, stop));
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

fn prune(entries: &mut Vec<(String, Seen)>, now_ms: u64) {
    entries.retain(|(_, seen)| now_ms.saturating_sub(seen.last_seen_ms) <= EXPIRY_MS);
}

#[allow(dead_code)]
fn record_into(entries: &mut Vec<(String, Seen)>, motd: String, address: String, now_ms: u64) {
    prune(entries, now_ms);
    if let Some(existing) = entries.iter_mut().find(|(addr, _)| *addr == address) {
        existing.1.motd = motd;
        existing.1.last_seen_ms = now_ms;
    } else {
        entries.push((
            address,
            Seen {
                motd,
                last_seen_ms: now_ms,
            },
        ));
    }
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
enum BindFailure {
    Listen(std::io::Error),
    Join(std::io::Error),
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
impl From<std::io::Error> for BindFailure {
    fn from(error: std::io::Error) -> Self {
        Self::Listen(error)
    }
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn bind_socket() -> Result<tokio::net::UdpSocket, BindFailure> {
    let socket = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::DGRAM, None)?;
    socket.set_reuse_address(true)?;
    #[cfg(target_os = "macos")]
    socket.set_reuse_port(true)?;
    let addr = std::net::SocketAddr::from((std::net::Ipv4Addr::UNSPECIFIED, PORT));
    socket.bind(&socket2::SockAddr::from(addr))?;
    socket
        .join_multicast_v4(&GROUP, &std::net::Ipv4Addr::UNSPECIFIED)
        .map_err(BindFailure::Join)?;
    socket.set_nonblocking(true)?;
    let std_socket: std::net::UdpSocket = socket.into();
    Ok(tokio::net::UdpSocket::from_std(std_socket)?)
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
async fn run(generation: u64, stop: Arc<AtomicBool>) {
    let socket = match bind_socket() {
        Ok(socket) => socket,
        Err(BindFailure::Listen(e)) => {
            crate::log_warn_once!("lan", "multicast listen failed: {e}");
            finish(generation);
            return;
        }
        Err(BindFailure::Join(e)) => {
            crate::log_warn_once!("lan", "multicast join failed: {e}");
            finish(generation);
            return;
        }
    };
    let mut buf = [0u8; 1024];
    while !stop.load(Ordering::Relaxed) {
        match tokio::time::timeout(POLL, socket.recv_from(&mut buf)).await {
            Ok(Ok((n, sender))) => {
                if let Some((motd, address)) = parse(&buf[..n], sender.ip()) {
                    record(generation, motd, address);
                }
            }
            Ok(Err(e)) => {
                crate::log_warn_once!("lan", "multicast receive failed: {e}");
                continue;
            }
            Err(_) => {}
        }
    }
}

#[cfg(any(target_arch = "wasm32", target_os = "android"))]
async fn run(generation: u64, stop: Arc<AtomicBool>) {
    let _ = (generation, stop);
}

#[allow(dead_code)]
fn parse(payload: &[u8], sender: std::net::IpAddr) -> Option<(String, String)> {
    if sender.is_unspecified() {
        return None;
    }
    let text = String::from_utf8_lossy(payload);
    let motd = field(&text, "[MOTD]", "[/MOTD]")?;
    let port_text = field(&text, "[AD]", "[/AD]")?;
    let port: u16 = port_text.parse().ok()?;
    if port == 0 {
        return None;
    }
    let address = std::net::SocketAddr::new(sender, port).to_string();
    let motd: String = motd.chars().filter(|c| !c.is_control()).collect();
    Some((motd, address))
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
        let payload = b"[MOTD]My World[/MOTD][AD]25565[/AD]";
        let sender: std::net::IpAddr = "192.168.1.5".parse().unwrap();
        assert_eq!(
            parse(payload, sender),
            Some(("My World".to_string(), "192.168.1.5:25565".to_string()))
        );
    }

    #[test]
    fn rejects_a_broadcast_with_an_invalid_port() {
        let sender: std::net::IpAddr = "192.168.1.5".parse().unwrap();
        assert_eq!(parse(b"[MOTD]x[/MOTD][AD]192.168.1.5[/AD]", sender), None);
        assert_eq!(
            parse(b"[MOTD]x[/MOTD][AD]192.168.1.5:25565[/AD]", sender),
            None
        );
        assert_eq!(parse(b"[MOTD]x[/MOTD][AD]nope[/AD]", sender), None);
        assert_eq!(parse(b"[MOTD]x[/MOTD][AD]70000[/AD]", sender), None);
        assert_eq!(parse(b"[MOTD]x[/MOTD][AD]0[/AD]", sender), None);
        assert_eq!(parse(b"[MOTD]x[/MOTD]", sender), None);
        assert_eq!(parse(b"[AD]25565[/AD]", sender), None);
        assert_eq!(parse(b"noise", sender), None);
        let unspecified: std::net::IpAddr = "0.0.0.0".parse().unwrap();
        assert_eq!(parse(b"[MOTD]x[/MOTD][AD]25565[/AD]", unspecified), None);
    }

    #[test]
    fn parses_fields_in_any_order() {
        let payload = b"[AD]25565[/AD][MOTD]My World[/MOTD]";
        let sender: std::net::IpAddr = "192.168.1.5".parse().unwrap();
        assert_eq!(
            parse(payload, sender),
            Some(("My World".to_string(), "192.168.1.5:25565".to_string()))
        );
    }

    #[test]
    fn parses_a_whitespace_padded_port() {
        let payload = b"[MOTD]My World[/MOTD][AD] 25565 [/AD]";
        let sender: std::net::IpAddr = "192.168.1.5".parse().unwrap();
        assert_eq!(
            parse(payload, sender),
            Some(("My World".to_string(), "192.168.1.5:25565".to_string()))
        );
    }

    #[test]
    fn a_blank_motd_still_parses() {
        let payload = b"[MOTD][/MOTD][AD]25565[/AD]";
        let sender: std::net::IpAddr = "10.0.0.2".parse().unwrap();
        assert_eq!(
            parse(payload, sender),
            Some((String::new(), "10.0.0.2:25565".to_string()))
        );
    }

    #[test]
    fn strips_control_characters_from_the_motd() {
        let payload = b"[MOTD]My\x07\nWorld[/MOTD][AD]25565[/AD]";
        let sender: std::net::IpAddr = "10.0.0.2".parse().unwrap();
        assert_eq!(
            parse(payload, sender),
            Some(("MyWorld".to_string(), "10.0.0.2:25565".to_string()))
        );
    }

    #[test]
    fn entries_expire_after_ten_seconds() {
        let mut entries = Vec::new();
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

    #[test]
    fn entries_keep_arrival_order() {
        let mut entries = Vec::new();
        record_into(
            &mut entries,
            "nine".to_string(),
            "10.0.0.9:25565".to_string(),
            1_000,
        );
        record_into(
            &mut entries,
            "two".to_string(),
            "10.0.0.2:25565".to_string(),
            1_100,
        );
        assert_eq!(
            entries
                .iter()
                .map(|(address, _)| address.as_str())
                .collect::<Vec<_>>(),
            vec!["10.0.0.9:25565", "10.0.0.2:25565"]
        );
    }

    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    #[ignore = "needs multicast loopback"]
    #[tokio::test]
    async fn receives_a_vanilla_multicast_broadcast() {
        stop();
        start();
        let sender = match tokio::net::UdpSocket::bind((std::net::Ipv4Addr::UNSPECIFIED, 0)).await {
            Ok(sender) => sender,
            Err(e) => {
                stop();
                panic!("bind test sender: {e}");
            }
        };
        let payload = b"[MOTD]Test World[/MOTD][AD]25565[/AD]";
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        let mut found = None;
        let mut send_error = None;
        while tokio::time::Instant::now() < deadline {
            start();
            if let Err(e) = sender.send_to(payload, (GROUP, PORT)).await {
                send_error = Some(e.to_string());
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
            if let Some(entry) = snapshot()
                .into_iter()
                .find(|entry| entry.motd == "Test World")
            {
                found = Some(entry);
                break;
            }
        }
        stop();
        if let Some(e) = send_error {
            panic!("send test broadcast: {e}");
        }
        let entry = found.expect("timed out waiting for the LAN entry");
        assert_eq!(entry.motd, "Test World");
        assert!(entry.address.ends_with(":25565"), "{}", entry.address);
        assert!(!entry.address.starts_with("0.0.0.0"), "{}", entry.address);
    }
}
