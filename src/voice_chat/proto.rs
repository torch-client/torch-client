use ring::aead::{AES_128_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};

use crate::util::wire::{Reader, write_varint};

const MAGIC: u8 = 0xFF;

const MAX_OPUS: usize = 1275;

const MAX_HOST: usize = 32767 * 3;

const PLAYER_SOUND: u8 = 0x2;
const GROUP_SOUND: u8 = 0x3;
const LOCATION_SOUND: u8 = 0x4;
const AUTHENTICATE: u8 = 0x5;
const AUTHENTICATE_ACK: u8 = 0x6;
const PING: u8 = 0x7;
const KEEP_ALIVE: u8 = 0x8;
const CONNECTION_CHECK: u8 = 0x9;
const CONNECTION_CHECK_ACK: u8 = 0xA;

pub(super) const REGISTER: &str = "minecraft:register";
pub(super) const SECRET: &str = "voicechat:secret";
pub(super) const REQUEST_SECRET: &str = "voicechat:request_secret";
const UPDATE_STATE: &str = "voicechat:update_state";
const CLIENT_STATE: &str = "voicechat:client_state";

const LISTENED: [&str; 11] = [
    SECRET,
    "voicechat:state",
    "voicechat:states",
    "voicechat:player_state",
    "voicechat:player_states",
    "voicechat:remove_state",
    "voicechat:add_group",
    "voicechat:remove_group",
    "voicechat:joined_group",
    "voicechat:add_category",
    "voicechat:remove_category",
];

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) enum Version {
    V20,
    V21,
}

impl Version {
    pub(super) fn announced(data: &[u8]) -> Option<Version> {
        data.split(|&b| b == 0)
            .filter_map(|name| match std::str::from_utf8(name).ok()? {
                CLIENT_STATE => Some(Version::V21),
                UPDATE_STATE | REQUEST_SECRET => Some(Version::V20),
                _ => None,
            })
            .max()
    }

    fn number(self) -> i32 {
        match self {
            Version::V20 => 20,
            Version::V21 => 21,
        }
    }

    pub(super) fn request(self) -> Vec<u8> {
        self.number().to_be_bytes().to_vec()
    }

    pub(super) fn own_state(self, listening: bool) -> (&'static str, Vec<u8>) {
        let disabled = u8::from(!listening);
        match self {
            Version::V20 => (UPDATE_STATE, vec![disabled]),
            Version::V21 => (CLIENT_STATE, vec![1, disabled]),
        }
    }
}

pub(super) fn register() -> Vec<u8> {
    LISTENED.join("\0").into_bytes()
}

#[derive(Debug, PartialEq)]
pub(super) struct Secret {
    key: [u8; 16],
    id: u128,
    proof: Vec<u8>,
    pub(super) port: i32,
    pub(super) keep_alive_ms: i32,
    pub(super) host: String,
}

impl Secret {
    pub(super) fn read(version: Version, data: &[u8]) -> Option<Secret> {
        let mut r = Reader::new(data);
        let key: [u8; 16] = r.take(16)?.try_into().ok()?;
        let connection = match version {
            Version::V20 => None,
            Version::V21 => Some(r.uuid()?),
        };
        let port = r.i32()?;
        let player = r.uuid()?;
        let _codec = r.u8()?;
        let _mtu = r.i32()?;
        let _distance = r.u64()?;
        let keep_alive_ms = r.i32()?;
        let _groups = r.u8()?;
        let len = r.count().filter(|&len| len <= MAX_HOST)?;
        let host = std::str::from_utf8(r.take(len)?).ok()?.to_owned();
        let proof = match version {
            Version::V20 => [&player.to_be_bytes()[..], &key[..]].concat(),
            Version::V21 => Vec::new(),
        };
        Some(Secret {
            key,
            id: connection.unwrap_or(player),
            proof,
            port,
            keep_alive_ms,
            host,
        })
    }
}

pub(super) fn endpoint(host: &str, game: &str, port: i32) -> Option<(String, u16)> {
    let valid = |port: i32| u16::try_from(port).ok().filter(|&port| port != 0);
    if let Ok(alone) = host.parse::<i32>() {
        return Some((game.to_owned(), valid(alone).or(valid(port))?));
    }
    let (name, given) = match host.strip_prefix('[').and_then(|rest| rest.split_once(']')) {
        Some((name, rest)) => (name, rest.strip_prefix(':')),
        None => match host.rsplit_once(':') {
            Some((name, given)) if !name.contains(':') => (name, Some(given)),
            _ => (host, None),
        },
    };
    let given = given.and_then(|given| valid(given.parse().ok()?));
    let name = if name.is_empty() { game } else { name };
    Some((name.to_owned(), given.or(valid(port))?))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Origin {
    Entity(u128),
    At([f64; 3]),
    Everywhere,
}

#[derive(Debug, PartialEq)]
pub(super) struct Sound<'a> {
    pub(super) channel: u128,
    pub(super) origin: Origin,
    pub(super) opus: &'a [u8],
    pub(super) sequence: i64,
    pub(super) range: f32,
}

#[derive(Debug, PartialEq)]
pub(super) enum Incoming<'a> {
    Sound(Sound<'a>),
    AuthenticateAck(&'a [u8]),
    ConnectionCheckAck,
    KeepAlive,
    Ping(&'a [u8]),
}

impl<'a> Incoming<'a> {
    pub(super) fn read(plain: &'a [u8]) -> Option<Incoming<'a>> {
        let mut r = Reader::new(plain);
        Some(match r.u8()? {
            kind @ (PLAYER_SOUND | GROUP_SOUND | LOCATION_SOUND) => {
                Incoming::Sound(sound(kind, &mut r)?)
            }
            AUTHENTICATE_ACK => Incoming::AuthenticateAck(r.rest()),
            CONNECTION_CHECK_ACK => Incoming::ConnectionCheckAck,
            KEEP_ALIVE => Incoming::KeepAlive,
            PING => Incoming::Ping(r.rest()),
            _ => return None,
        })
    }
}

fn sound<'a>(kind: u8, r: &mut Reader<'a>) -> Option<Sound<'a>> {
    let channel = r.uuid()?;
    let sender = r.uuid()?;
    let origin = match kind {
        PLAYER_SOUND => Origin::Entity(sender),
        GROUP_SOUND => Origin::Everywhere,
        _ => {
            let mut axis = || r.u64().map(f64::from_bits).filter(|v| v.is_finite());
            Origin::At([axis()?, axis()?, axis()?])
        }
    };
    let len = r.count().filter(|&len| len <= MAX_OPUS)?;
    let opus = r.take(len)?;
    let sequence = r.u64()? as i64;
    let range = match kind {
        GROUP_SOUND => f32::INFINITY,
        _ => f32::from_be_bytes(r.take(4)?.try_into().ok()?),
    };
    (range > 0.0).then_some(Sound {
        channel,
        origin,
        opus,
        sequence,
        range,
    })
}

pub(super) struct Cipher {
    key: LessSafeKey,
    random: SystemRandom,
    id: u128,
    proof: Vec<u8>,
}

impl Cipher {
    pub(super) fn new(secret: &Secret) -> Option<Cipher> {
        let key = LessSafeKey::new(UnboundKey::new(&AES_128_GCM, &secret.key).ok()?);
        Some(Cipher {
            key,
            random: SystemRandom::new(),
            id: secret.id,
            proof: secret.proof.clone(),
        })
    }

    pub(super) fn authenticate(&self) -> Option<Vec<u8>> {
        self.seal(AUTHENTICATE, &self.proof)
    }

    pub(super) fn connection_check(&self, ack: &[u8]) -> Option<Vec<u8>> {
        self.seal(CONNECTION_CHECK, ack)
    }

    pub(super) fn keep_alive(&self) -> Option<Vec<u8>> {
        self.seal(KEEP_ALIVE, &[])
    }

    pub(super) fn pong(&self, ping: &[u8]) -> Option<Vec<u8>> {
        self.seal(PING, ping)
    }

    fn seal(&self, kind: u8, body: &[u8]) -> Option<Vec<u8>> {
        let mut out = vec![MAGIC];
        out.extend_from_slice(&self.id.to_be_bytes());
        let payload = self.encrypt(kind, body)?;
        write_varint(&mut out, i32::try_from(payload.len()).ok()?);
        out.extend_from_slice(&payload);
        Some(out)
    }

    fn encrypt(&self, kind: u8, body: &[u8]) -> Option<Vec<u8>> {
        let mut nonce = [0; NONCE_LEN];
        self.random.fill(&mut nonce).ok()?;
        let mut sealed = Vec::with_capacity(1 + body.len() + AES_128_GCM.tag_len());
        sealed.push(kind);
        sealed.extend_from_slice(body);
        self.key
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::empty(),
                &mut sealed,
            )
            .ok()?;
        Some([&nonce[..], &sealed[..]].concat())
    }

    pub(super) fn open<'a>(&self, packet: &'a mut [u8]) -> Option<&'a [u8]> {
        let mut r = Reader::new(packet);
        if r.u8()? != MAGIC || r.count()? != r.remaining() {
            return None;
        }
        let at = r.pos();
        self.decrypt(&mut packet[at..])
    }

    fn decrypt<'a>(&self, payload: &'a mut [u8]) -> Option<&'a [u8]> {
        let (nonce, sealed) = payload.split_at_mut_checked(NONCE_LEN)?;
        let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
        let plain = self.key.open_in_place(nonce, Aad::empty(), sealed).ok()?;
        Some(plain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; 16] = [7; 16];
    const PLAYER: u128 = 0x1111;
    const CONNECTION: u128 = 0x2222;

    fn secret(version: Version, host: &str) -> Vec<u8> {
        let mut out = KEY.to_vec();
        if version == Version::V21 {
            out.extend(CONNECTION.to_be_bytes());
        }
        out.extend(24454i32.to_be_bytes());
        out.extend(PLAYER.to_be_bytes());
        out.push(0);
        out.extend(1024i32.to_be_bytes());
        out.extend(48f64.to_be_bytes());
        out.extend(1000i32.to_be_bytes());
        out.push(1);
        write_varint(&mut out, host.len() as i32);
        out.extend(host.as_bytes());
        out.push(1);
        out
    }

    #[test]
    fn the_later_announced_version_wins() {
        assert_eq!(
            Version::announced(b"a:b\0voicechat:update_state"),
            Some(Version::V20)
        );
        assert_eq!(
            Version::announced(
                b"voicechat:client_state\0voicechat:update_state\0voicechat:request_secret"
            ),
            Some(Version::V21)
        );
        assert_eq!(Version::announced(b"a:b\0c:d"), None);
        assert_eq!(Version::announced(b""), None);
    }

    #[test]
    fn secrets_read_in_both_versions() {
        let old = Secret::read(Version::V20, &secret(Version::V20, "")).unwrap();
        assert_eq!((old.id, old.port, old.keep_alive_ms), (PLAYER, 24454, 1000));
        assert_eq!(old.proof, [&PLAYER.to_be_bytes()[..], &KEY[..]].concat());

        let new = Secret::read(Version::V21, &secret(Version::V21, "voice.example.com")).unwrap();
        assert_eq!(
            (new.id, new.host.as_str()),
            (CONNECTION, "voice.example.com")
        );
        assert!(new.proof.is_empty());

        let whole = secret(Version::V20, "host");
        for cut in 0..whole.len() - 1 {
            assert_eq!(
                Secret::read(Version::V20, &whole[..cut]),
                None,
                "cut at {cut}"
            );
        }
    }

    #[test]
    fn voice_hosts_parse() {
        let at = |host| endpoint(host, "10.0.0.1", 24454).unwrap();
        assert_eq!(at(""), ("10.0.0.1".to_owned(), 24454));
        assert_eq!(at("25000"), ("10.0.0.1".to_owned(), 25000));
        assert_eq!(
            at("voice.example.com"),
            ("voice.example.com".to_owned(), 24454)
        );
        assert_eq!(
            at("voice.example.com:25000"),
            ("voice.example.com".to_owned(), 25000)
        );
        assert_eq!(at("[2001:db8::1]:25000"), ("2001:db8::1".to_owned(), 25000));
        assert_eq!(at("[2001:db8::1]"), ("2001:db8::1".to_owned(), 24454));
        assert_eq!(endpoint("", "10.0.0.1", 0), None);
    }

    #[test]
    fn packets_open_only_whole_and_under_their_key() {
        let cipher =
            Cipher::new(&Secret::read(Version::V21, &secret(Version::V21, "")).unwrap()).unwrap();
        let payload = cipher.encrypt(PING, b"body").unwrap();
        let mut packet = vec![MAGIC];
        write_varint(&mut packet, payload.len() as i32);
        packet.extend(&payload);

        let plain = cipher.open(&mut packet.clone()).unwrap().to_vec();
        assert_eq!(Incoming::read(&plain), Some(Incoming::Ping(b"body")));

        for cut in 0..packet.len() {
            assert_eq!(
                cipher.open(&mut packet[..cut].to_vec()),
                None,
                "cut at {cut}"
            );
        }
        *packet.last_mut().unwrap() ^= 1;
        assert_eq!(cipher.open(&mut packet), None);
    }

    #[test]
    fn our_packets_lead_with_the_session_id() {
        let cipher =
            Cipher::new(&Secret::read(Version::V21, &secret(Version::V21, "")).unwrap()).unwrap();
        let packet = cipher.keep_alive().unwrap();
        assert_eq!(packet[0], MAGIC);
        assert_eq!(packet[1..17], CONNECTION.to_be_bytes());
        assert_eq!(usize::from(packet[17]), NONCE_LEN + 1 + 16);
        assert_eq!(packet.len(), 18 + usize::from(packet[17]));
    }

    #[test]
    fn sounds_read_by_kind() {
        let build = |kind: u8, middle: &[u8], range: Option<f32>| {
            let mut out = vec![kind];
            out.extend(5u128.to_be_bytes());
            out.extend(6u128.to_be_bytes());
            out.extend(middle);
            out.extend([3, 1, 2, 3]);
            out.extend(9i64.to_be_bytes());
            out.extend(range.into_iter().flat_map(f32::to_be_bytes));
            out.push(0);
            out
        };
        let sound = |origin, range| {
            Incoming::Sound(Sound {
                channel: 5,
                origin,
                opus: &[1, 2, 3],
                sequence: 9,
                range,
            })
        };

        let player = build(PLAYER_SOUND, &[], Some(48.0));
        assert_eq!(
            Incoming::read(&player),
            Some(sound(Origin::Entity(6), 48.0))
        );
        let group = build(GROUP_SOUND, &[], None);
        assert_eq!(
            Incoming::read(&group),
            Some(sound(Origin::Everywhere, f32::INFINITY))
        );
        let place: Vec<u8> = [1.0f64, -2.0, 3.5]
            .into_iter()
            .flat_map(f64::to_be_bytes)
            .collect();
        let located = build(LOCATION_SOUND, &place, Some(16.0));
        assert_eq!(
            Incoming::read(&located),
            Some(sound(Origin::At([1.0, -2.0, 3.5]), 16.0))
        );
        assert_eq!(
            Incoming::read(&build(PLAYER_SOUND, &[], Some(f32::NAN))),
            None
        );
    }
}
