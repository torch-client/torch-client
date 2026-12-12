//! The Minecraft 26.4 login key exchange.
//!
//! 26.3 and older used an RSA encrypted shared secret. 26.4 uses an ephemeral
//! X25519 key agreement, HKDF-SHA256 and per-direction AES-128-CFB8 keys and
//! IVs. This module implements the client side of that exchange.

use hkdf::Hkdf;
use hmac::{Hmac, KeyInit, Mac};
use rand::{TryRng, rngs::SysRng};
use sha2::Sha256;
use x25519_dalek::{PublicKey, StaticSecret};

/// X.509 `SubjectPublicKeyInfo` prefix of an X25519 key (OID 1.3.101.110).
const X25519_SPKI_PREFIX: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x6e, 0x03, 0x21, 0x00,
];

/// Length of an X25519 public key in its X.509 form.
pub const PUBLIC_KEY_LEN: usize = 44;

/// Length of the HMAC-SHA256 integrity signature.
pub const SIGNATURE_LEN: usize = 32;

/// The fixed part of the HKDF salt (`SessionKeyExchange.SALT`).
const HKDF_SALT: [u8; 24] = {
    let a = 3_195_254_534_265_565_831_i64.to_be_bytes();
    let b = 8_302_438_179_253_405_948_i64.to_be_bytes();
    let c = 6_794_457_759_077_931_664_i64.to_be_bytes();
    let mut out = [0u8; 24];
    let mut i = 0;
    while i < 8 {
        out[i] = a[i];
        out[8 + i] = b[i];
        out[16 + i] = c[i];
        i += 1;
    }
    out
};

const SEPARATOR: u8 = b'+';

/// The server's `key` packet, as needed by the exchange.
#[derive(Clone, Copy, Debug)]
pub struct ServerKey<'a> {
    pub salt: i64,
    pub server_id: &'a str,
    pub server_key: &'a [u8],
    pub should_authenticate: bool,
}

/// One AES-128-CFB8 key and IV.
#[derive(Clone, PartialEq, Eq)]
pub struct StreamKey {
    pub key: [u8; 16],
    pub iv: [u8; 16],
}

impl std::fmt::Debug for StreamKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StreamKey([redacted])")
    }
}

/// A client X25519 key pair.
#[derive(Clone)]
pub struct ClientKeyPair {
    secret: StaticSecret,
    public: PublicKey,
}

impl ClientKeyPair {
    /// A fresh key pair from the operating system's CSPRNG.
    pub fn generate() -> Self {
        let mut bytes = [0u8; 32];
        SysRng
            .try_fill_bytes(&mut bytes)
            .expect("the system random number generator");
        Self::from_secret_bytes(bytes)
    }

    /// A key pair from fixed secret scalar bytes.
    pub fn from_secret_bytes(bytes: [u8; 32]) -> Self {
        let secret = StaticSecret::from(bytes);
        let public = PublicKey::from(&secret);
        Self { secret, public }
    }

    /// The public key in its X.509 wire form.
    pub fn public_key_der(&self) -> [u8; PUBLIC_KEY_LEN] {
        spki(self.public.as_bytes())
    }
}

impl std::fmt::Debug for ClientKeyPair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ClientKeyPair([redacted])")
    }
}

/// What the client answers the server's `key` packet with, and the keys of
/// the encrypted connection.
#[derive(Clone)]
pub struct KeyResponse {
    client_key: [u8; PUBLIC_KEY_LEN],
    signature: [u8; SIGNATURE_LEN],
    join_digest: String,
    inbound: StreamKey,
    outbound: StreamKey,
}

impl std::fmt::Debug for KeyResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyResponse")
            .field("join_digest", &self.join_digest)
            .finish_non_exhaustive()
    }
}

impl KeyResponse {
    /// The client's X.509 public key for the serverbound `key` packet.
    pub fn client_key(&self) -> &[u8; PUBLIC_KEY_LEN] {
        &self.client_key
    }

    /// The integrity signature for the serverbound `key` packet.
    pub fn signature(&self) -> &[u8; SIGNATURE_LEN] {
        &self.signature
    }

    /// The `serverId` for the session server's join call when online mode is
    /// requested.
    pub fn join_digest(&self) -> &str {
        &self.join_digest
    }

    /// The key and IV that decrypt what the server sends.
    pub fn inbound(&self) -> &StreamKey {
        &self.inbound
    }

    /// The key and IV that encrypt what the client sends.
    pub fn outbound(&self) -> &StreamKey {
        &self.outbound
    }
}

/// Answers the server's `key` packet with a fresh key pair.
pub fn respond_to_key_packet(
    server: &ServerKey<'_>,
    player_name: &str,
    protocol: i32,
) -> Result<KeyResponse, KeyExchangeError> {
    respond_with_key_pair(server, player_name, protocol, &ClientKeyPair::generate())
}

/// Answers the server's `key` packet with a given client key pair.
pub fn respond_with_key_pair(
    server: &ServerKey<'_>,
    player_name: &str,
    protocol: i32,
    client: &ClientKeyPair,
) -> Result<KeyResponse, KeyExchangeError> {
    let server_point = parse_spki(server.server_key)?;
    let shared = client.secret.diffie_hellman(&PublicKey::from(server_point));
    if !shared.was_contributory() {
        return Err(KeyExchangeError::InvalidPublicKey(
            "X25519 key of small order".into(),
        ));
    }
    let server_der = spki(&server_point);
    let client_der = client.public_key_der();

    let mut salt = [0u8; 32];
    salt[..8].copy_from_slice(&server.salt.to_be_bytes());
    salt[8..].copy_from_slice(&HKDF_SALT);
    let hk = Hkdf::<Sha256>::new(Some(&salt), shared.as_bytes());
    let names = format!("a={};b={}", server.server_id, player_name);
    let connection = format!("{names};protocol={protocol}");
    let expand = |info: String, out: &mut [u8]| {
        hk.expand(info.as_bytes(), out)
            .expect("HKDF-SHA256 output of at most 32 bytes");
    };
    let mut a_to_b = [0u8; 16];
    let mut b_to_a = [0u8; 16];
    let mut auth_key = [0u8; 32];
    let mut integrity_key = [0u8; 32];
    expand(format!("a_to_b;{connection}"), &mut a_to_b);
    expand(format!("b_to_a;{connection}"), &mut b_to_a);
    expand(format!("authenticate;{names}"), &mut auth_key);
    expand(format!("verify;{names}"), &mut integrity_key);

    let mut mac = hmac(&integrity_key);
    mac.update(&protocol.to_be_bytes());
    mac.update(&[SEPARATOR]);
    mac.update(&server.salt.to_be_bytes());
    mac.update(&[SEPARATOR]);
    mac.update(&[if server.should_authenticate { 1 } else { 2 }]);
    mac.update(&[SEPARATOR]);
    mac.update(server.server_id.as_bytes());
    mac.update(&[SEPARATOR]);
    mac.update(&server_der);
    mac.update(&[SEPARATOR]);
    mac.update(player_name.as_bytes());
    mac.update(&[SEPARATOR]);
    mac.update(&client_der);
    let signature: [u8; SIGNATURE_LEN] = mac.finalize().into_bytes().into();

    let mut mac = hmac(&auth_key);
    mac.update(&server_der);
    mac.update(&[SEPARATOR]);
    mac.update(&client_der);
    let auth: [u8; 32] = mac.finalize().into_bytes().into();
    let join_digest = base32hex(&auth[..25]);

    let (iv_server_to_client, iv_client_to_server) = stream_ivs(&signature);
    Ok(KeyResponse {
        client_key: client_der,
        signature,
        join_digest,
        inbound: StreamKey {
            key: a_to_b,
            iv: iv_server_to_client,
        },
        outbound: StreamKey {
            key: b_to_a,
            iv: iv_client_to_server,
        },
    })
}

fn hmac(key: &[u8; 32]) -> Hmac<Sha256> {
    <Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("HMAC takes any key length")
}

fn spki(key: &[u8; 32]) -> [u8; PUBLIC_KEY_LEN] {
    let mut out = [0u8; PUBLIC_KEY_LEN];
    out[..X25519_SPKI_PREFIX.len()].copy_from_slice(&X25519_SPKI_PREFIX);
    out[X25519_SPKI_PREFIX.len()..].copy_from_slice(key);
    out
}

fn parse_spki(der: &[u8]) -> Result<[u8; 32], KeyExchangeError> {
    if der.len() != PUBLIC_KEY_LEN || !der.starts_with(&X25519_SPKI_PREFIX) {
        return Err(KeyExchangeError::InvalidPublicKey(format!(
            "not an X.509 X25519 public key ({} bytes)",
            der.len()
        )));
    }
    Ok(der[X25519_SPKI_PREFIX.len()..]
        .try_into()
        .expect("32 bytes"))
}

/// `java.util.Random(Arrays.hashCode(signature))`, 16 + 16 bytes of
/// `nextBytes`.
fn stream_ivs(signature: &[u8; SIGNATURE_LEN]) -> ([u8; 16], [u8; 16]) {
    let hash = signature.iter().fold(1i32, |h, &b| {
        h.wrapping_mul(31).wrapping_add(i32::from(b as i8))
    });
    let mut rng = JavaRandom::new(i64::from(hash));
    let mut a = [0u8; 16];
    let mut b = [0u8; 16];
    rng.next_bytes(&mut a);
    rng.next_bytes(&mut b);
    (a, b)
}

/// `java.util.Random`: the 48-bit linear congruential generator.
struct JavaRandom(u64);

impl JavaRandom {
    const MULTIPLIER: u64 = 0x5_DEEC_E66D;
    const MASK: u64 = (1 << 48) - 1;

    fn new(seed: i64) -> Self {
        JavaRandom((seed as u64 ^ Self::MULTIPLIER) & Self::MASK)
    }

    fn next_int(&mut self) -> i32 {
        self.0 = (self.0.wrapping_mul(Self::MULTIPLIER).wrapping_add(0xB)) & Self::MASK;
        (self.0 >> 16) as i32
    }

    fn next_bytes(&mut self, out: &mut [u8]) {
        for chunk in out.chunks_mut(4) {
            let mut rnd = self.next_int();
            for b in chunk {
                *b = rnd as u8;
                rnd >>= 8;
            }
        }
    }
}

/// Upper-case base32hex (RFC 4648 section 7) without padding.
fn base32hex(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHIJKLMNOPQRSTUV";
    let mut out = String::with_capacity(bytes.len().div_ceil(5) * 8);
    let mut acc: u64 = 0;
    let mut bits = 0;
    for &b in bytes {
        acc = (acc << 8) | u64::from(b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(ALPHABET[((acc >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(ALPHABET[((acc << (5 - bits)) & 31) as usize] as char);
    }
    out
}

#[derive(Debug, thiserror::Error)]
pub enum KeyExchangeError {
    #[error("invalid X25519 public key: {0}")]
    InvalidPublicKey(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    fn scalar(start: u8) -> [u8; 32] {
        std::array::from_fn(|i| start.wrapping_add((i as u8).wrapping_mul(7)))
    }

    /// Known answers from the vanilla 26.4 classes, same fixed scalars as the
    /// Ghast project uses.
    #[test]
    fn matches_vanilla_26_4() {
        struct Case {
            player: &'static str,
            salt: i64,
            auth: bool,
            signature: &'static str,
            join: &'static str,
            a_to_b: &'static str,
            b_to_a: &'static str,
            iv_s2c: &'static str,
            iv_c2s: &'static str,
        }
        let cases = [
            Case {
                player: "Ghast_Bot",
                salt: -81_985_529_216_486_895,
                auth: true,
                signature: "56c75db2fb357f9fd8ce764beb08f21aa9f785b5c55dc6f8427d6dfd2a5b9b0b",
                join: "KCTT0222JCK7MD2C05LIU7OGEQD75U62HI8MED70",
                a_to_b: "56f2083b4439ffecf3950ac66497d460",
                b_to_a: "f8add00773a1aa335e319dc27d67de12",
                iv_s2c: "60066395d57ad7c9d5bc2fa65c46689e",
                iv_c2s: "d43e224ba786de9b75b343856a0fa175",
            },
            Case {
                player: "Steve",
                salt: 42,
                auth: false,
                signature: "3a4d8cee5794184fe88d420643fcd5841ed75edcd1c8a1b4357ddeb7b8512049",
                join: "PEJ4CU4PVVN2I6V6VTODQLL9MRDI8CA5ASISO391",
                a_to_b: "7864e5de69fd2a4e26a1021004394e4e",
                b_to_a: "18ce77a3d8918d059f3fda25bb46564e",
                iv_s2c: "026daf84566c7f1f471b34d11c643bec",
                iv_c2s: "5ab08aa90b7503b487bc4b55cf245ffe",
            },
        ];
        let server_pub = hex(
            "302a300506032b656e032100c8feca81be196cdf2cadeabf13c4903d7632dce4955aa68b6e5d9adef54e2616",
        );
        let client = ClientKeyPair::from_secret_bytes(scalar(100));
        assert_eq!(
            client.public_key_der().to_vec(),
            hex(
                "302a300506032b656e032100a2ce93c64b85e78a62d23d888e41770269b04dc5565edd1db54030ae3781ef6e"
            )
        );
        assert_eq!(
            ClientKeyPair::from_secret_bytes(scalar(1))
                .public_key_der()
                .to_vec(),
            server_pub
        );
        for c in cases {
            let server = ServerKey {
                salt: c.salt,
                server_id: "server",
                server_key: &server_pub,
                should_authenticate: c.auth,
            };
            let r = respond_with_key_pair(&server, c.player, 778, &client).unwrap();
            assert_eq!(r.signature().to_vec(), hex(c.signature), "{}", c.player);
            assert_eq!(r.join_digest(), c.join);
            assert_eq!(r.inbound().key.to_vec(), hex(c.a_to_b));
            assert_eq!(r.outbound().key.to_vec(), hex(c.b_to_a));
            assert_eq!(r.inbound().iv.to_vec(), hex(c.iv_s2c));
            assert_eq!(r.outbound().iv.to_vec(), hex(c.iv_c2s));
            assert_eq!(r.client_key(), &client.public_key_der());
        }
    }

    #[test]
    fn java_random_and_base32hex() {
        let mut r = JavaRandom::new(42);
        assert_eq!(r.next_int(), -1_170_105_035);
        let mut r = JavaRandom::new(42);
        let mut b = [0u8; 5];
        r.next_bytes(&mut b);
        assert_eq!(&b[..4], &(-1_170_105_035_i32).to_le_bytes());
        assert_eq!(base32hex(b"fooba"), "CPNMUOJ1");
        assert_eq!(base32hex(b"f"), "CO");
        assert_eq!(base32hex(b""), "");
    }
}
