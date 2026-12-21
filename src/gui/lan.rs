use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};

use tokio::net::UdpSocket;
use tokio::sync::oneshot;

const MULTICAST_GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 2, 60);
const PING_PORT: u16 = 4445;
const PACKET_LEN: usize = 1024;
const WSAEMSGSIZE: i32 = 10040;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanServer {
    pub motd: String,
    pub address: String,
}

#[derive(Default)]
struct LanServerList {
    servers: Vec<LanServer>,
    dirty: bool,
}

impl LanServerList {
    fn add(&mut self, ping: &str, sender: IpAddr) {
        let Some(port) = parse_address(ping) else {
            return;
        };
        let address = format!("{sender}:{port}");
        if self.servers.iter().any(|s| s.address == address) {
            return;
        }
        self.servers.push(LanServer {
            motd: parse_motd(ping).to_owned(),
            address,
        });
        self.dirty = true;
    }
}

pub struct LanDetector {
    list: Arc<Mutex<LanServerList>>,
    _stop: oneshot::Sender<()>,
}

impl LanDetector {
    pub fn start() -> Self {
        let list = Arc::new(Mutex::new(LanServerList::default()));
        let (stop, stopped) = oneshot::channel();
        crate::platform::executor::spawn_detached(detect(Arc::clone(&list), stopped));
        LanDetector { list, _stop: stop }
    }

    pub fn take_dirty(&self) -> Option<Vec<LanServer>> {
        let mut list = self.list.lock().unwrap();
        std::mem::take(&mut list.dirty).then(|| list.servers.clone())
    }
}

async fn detect(list: Arc<Mutex<LanServerList>>, mut stopped: oneshot::Receiver<()>) {
    let socket = match open_socket() {
        Ok(socket) => socket,
        Err(e) => {
            crate::log_warn!("lan", "Unable to start LAN server detection: {e}");
            return;
        }
    };
    let mut buf = [0u8; PACKET_LEN];
    loop {
        let received = tokio::select! {
            _ = &mut stopped => return,
            received = socket.recv_from(&mut buf) => received,
        };
        match received {
            Ok((len, sender)) => {
                let ping = String::from_utf8_lossy(&buf[..len]);
                list.lock().unwrap().add(&ping, sender.ip());
            }
            Err(e) if e.raw_os_error() == Some(WSAEMSGSIZE) => {}
            Err(e) => {
                crate::log_warn!("lan", "Couldn't ping server: {e}");
                return;
            }
        }
    }
}

fn open_socket() -> std::io::Result<UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};

    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_reuse_address(true)?;
    #[cfg(target_os = "macos")]
    socket.set_reuse_port(true)?;
    socket.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, PING_PORT)).into())?;
    socket.join_multicast_v4(&MULTICAST_GROUP, &Ipv4Addr::UNSPECIFIED)?;
    socket.set_nonblocking(true)?;
    UdpSocket::from_std(socket.into())
}

fn parse_motd(ping: &str) -> &str {
    between(ping, "[MOTD]", "[/MOTD]").unwrap_or("missing no")
}

fn parse_address(ping: &str) -> Option<&str> {
    let (_, rest) = ping.split_once("[/MOTD]")?;
    if rest.contains("[/MOTD]") {
        return None;
    }
    between(rest, "[AD]", "[/AD]")
}

fn between<'a>(text: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let (_, rest) = text.split_once(open)?;
    Some(rest.split_once(close)?.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SENDER: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 5));

    #[test]
    fn the_address_is_the_sender_and_the_announced_port() {
        let mut list = LanServerList::default();
        list.add("[MOTD]Steve - New World[/MOTD][AD]54321[/AD]", SENDER);
        let found = LanServer {
            motd: "Steve - New World".into(),
            address: format!("{SENDER}:54321"),
        };
        assert_eq!(list.servers, [found]);
    }

    #[test]
    fn malformed_pings_parse_as_vanilla_does() {
        assert_eq!(parse_motd("[AD]1[/AD]"), "missing no");
        assert_eq!(parse_address("[AD]1[/AD]"), None);
        assert_eq!(parse_address("[AD]1[/AD][MOTD]a[/MOTD]"), None);
        assert_eq!(parse_address("[MOTD]a[/MOTD][/MOTD][AD]1[/AD]"), None);
        assert_eq!(parse_address("[MOTD]a[/MOTD][AD]1"), None);
    }

    #[test]
    fn a_repeated_ping_changes_nothing() {
        let mut list = LanServerList::default();
        list.add("[MOTD]a[/MOTD][AD]1[/AD]", SENDER);
        list.dirty = false;
        list.add("[MOTD]b[/MOTD][AD]1[/AD]", SENDER);
        assert!(!list.dirty);
        assert_eq!(list.servers.len(), 1);
    }
}
