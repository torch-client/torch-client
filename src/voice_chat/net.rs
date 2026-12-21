use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::playback::{MAX_CHANNELS, Mix, Talker};
use super::proto::{Cipher, Incoming, Secret, Sound, endpoint};

const WAIT: Duration = Duration::from_millis(200);

const RETRY: Duration = Duration::from_secs(1);

const SLOW_RETRY: Duration = Duration::from_secs(10);
const PATIENCE: u32 = 10;

const MISSED: u64 = 10;

const QUIET: Duration = Duration::from_millis(250);

const IDLE: Duration = Duration::from_secs(30);

const MAX_PACKET: usize = 4096;

pub(super) struct Session {
    stop: Arc<AtomicBool>,
    connected: Arc<AtomicBool>,
    pub(super) mix: Arc<Mix>,
}

impl Session {
    pub(super) fn start(secret: Secret, game: String) -> Option<Session> {
        let stop = Arc::new(AtomicBool::new(false));
        let mix = Arc::new(Mix::default());
        let connected = Arc::new(AtomicBool::new(false));
        let (theirs, up, voices) = (stop.clone(), connected.clone(), mix.clone());
        let spawned = std::thread::Builder::new()
            .name("voice chat".to_owned())
            .spawn(move || {
                if let Err(e) = run(&secret, &game, &theirs, up, &voices) {
                    crate::log_warn!("voice", "voice chat stopped: {e}");
                }
            });
        if let Err(e) = spawned {
            crate::log_warn!("voice", "cannot start the voice thread: {e}");
            return None;
        }
        Some(Session {
            stop,
            connected,
            mix,
        })
    }

    pub(super) fn connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

enum Stage {
    Authenticating,
    Checking(Vec<u8>),
    Connected,
}

struct Link {
    socket: UdpSocket,
    server: SocketAddr,
    cipher: Cipher,
    stage: Stage,
    up: Arc<AtomicBool>,
    tries: u32,
    tried: Option<Instant>,
    alive: Instant,
    timeout: Duration,
    talkers: HashMap<u128, Talker>,
    broken: HashSet<u128>,
    pcm: Vec<f32>,
}

fn run(
    secret: &Secret,
    game: &str,
    stop: &AtomicBool,
    up: Arc<AtomicBool>,
    mix: &Mix,
) -> Result<(), String> {
    let (host, port) =
        endpoint(&secret.host, game, secret.port).ok_or("the server gave no usable port")?;
    let found: Vec<SocketAddr> = (host.as_str(), port)
        .to_socket_addrs()
        .map_err(|e| format!("{host} does not resolve: {e}"))?
        .collect();
    let server = *found
        .iter()
        .find(|address| address.is_ipv4())
        .or(found.first())
        .ok_or_else(|| format!("{host} has no address"))?;
    let socket = match server {
        SocketAddr::V4(_) => UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)),
        SocketAddr::V6(_) => UdpSocket::bind((Ipv6Addr::UNSPECIFIED, 0)),
    }
    .map_err(|e| format!("no UDP socket: {e}"))?;
    socket
        .set_read_timeout(Some(WAIT))
        .map_err(|e| format!("no receive timeout: {e}"))?;

    let mut link = Link {
        socket,
        server,
        cipher: Cipher::new(secret).ok_or("the server's key is not usable")?,
        stage: Stage::Authenticating,
        up,
        tries: 0,
        tried: None,
        alive: Instant::now(),
        timeout: Duration::from_millis(u64::from(secret.keep_alive_ms.max(1) as u32) * MISSED),
        talkers: HashMap::new(),
        broken: HashSet::new(),
        pcm: Vec::new(),
    };
    let mut buffer = [0; MAX_PACKET];
    while !stop.load(Ordering::Relaxed) {
        link.upkeep(Instant::now(), mix);
        match link.socket.recv_from(&mut buffer) {
            Ok((len, _)) => link.receive(&mut buffer[..len], mix),
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                ) => {}
            Err(e) => {
                crate::log_debug!("voice", "receive failed: {e}");
                std::thread::sleep(WAIT);
            }
        }
    }
    Ok(())
}

impl Link {
    fn send(&self, packet: Option<Vec<u8>>) {
        let Some(packet) = packet else { return };
        if let Err(e) = self.socket.send_to(&packet, self.server) {
            crate::log_debug!("voice", "send failed: {e}");
        }
    }

    fn enter(&mut self, stage: Stage) {
        self.up
            .store(matches!(stage, Stage::Connected), Ordering::Relaxed);
        self.stage = stage;
        self.tries = 0;
        self.tried = None;
    }

    fn connected(&mut self) {
        if !matches!(self.stage, Stage::Connected) {
            crate::log_info!("voice", "connected to the voice server");
            self.enter(Stage::Connected);
        }
        self.alive = Instant::now();
    }

    fn upkeep(&mut self, now: Instant, mix: &Mix) {
        self.talkers.retain(|&channel, talker| {
            let silent = now.duration_since(talker.heard);
            if silent >= IDLE {
                mix.remove(channel);
            } else if silent >= QUIET {
                mix.finish(channel);
            }
            silent < IDLE
        });
        if matches!(self.stage, Stage::Connected) {
            if now.duration_since(self.alive) < self.timeout {
                return;
            }
            crate::log_warn!("voice", "the voice server went quiet; connecting again");
            self.enter(Stage::Authenticating);
        }
        if matches!(self.stage, Stage::Checking(_)) && self.tries >= PATIENCE {
            self.enter(Stage::Authenticating);
        }
        let wait = if self.tries < PATIENCE {
            RETRY
        } else {
            SLOW_RETRY
        };
        if self.tried.is_some_and(|at| now.duration_since(at) < wait) {
            return;
        }
        self.tried = Some(now);
        self.tries += 1;
        if self.tries == PATIENCE {
            crate::log_warn!(
                "voice",
                "no answer from the voice server; its UDP port may be closed"
            );
        }
        self.send(match &self.stage {
            Stage::Checking(ack) => self.cipher.connection_check(ack),
            _ => self.cipher.authenticate(),
        });
    }

    fn receive(&mut self, packet: &mut [u8], mix: &Mix) {
        let Some(plain) = self.cipher.open(packet) else {
            return;
        };
        match Incoming::read(plain) {
            Some(Incoming::AuthenticateAck(body)) => match &mut self.stage {
                Stage::Connected => {}
                Stage::Checking(ack) => *ack = body.to_vec(),
                Stage::Authenticating => self.enter(Stage::Checking(body.to_vec())),
            },
            Some(Incoming::ConnectionCheckAck) => self.connected(),
            Some(Incoming::KeepAlive) => {
                self.connected();
                self.send(self.cipher.keep_alive());
            }
            Some(Incoming::Ping(body)) => self.send(self.cipher.pong(body)),
            Some(Incoming::Sound(sound)) => self.hear(&sound, mix),
            None => {}
        }
    }

    fn hear(&mut self, sound: &Sound, mix: &Mix) {
        if self.broken.contains(&sound.channel) {
            return;
        }
        let now = Instant::now();
        if !self.talkers.contains_key(&sound.channel) {
            if self.talkers.len() >= MAX_CHANNELS {
                return;
            }
            let Some(talker) = Talker::new(now) else {
                return;
            };
            self.talkers.insert(sound.channel, talker);
        }
        let Some(talker) = self.talkers.get_mut(&sound.channel) else {
            return;
        };
        self.pcm.clear();
        let decoded = catch_unwind(AssertUnwindSafe(|| {
            talker.receive(sound.sequence, sound.opus, now, &mut self.pcm)
        }));
        match decoded {
            Ok(ended) => mix.push(sound.channel, sound.origin, sound.range, &self.pcm, ended),
            Err(_) => {
                crate::log_warn_once!("voice", "the Opus decoder failed on a voice packet");
                self.talkers.remove(&sound.channel);
                self.broken.insert(sound.channel);
                mix.remove(sound.channel);
            }
        }
    }
}
