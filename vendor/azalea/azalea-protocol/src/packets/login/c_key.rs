use std::io::{self, Cursor, Write};
use std::sync::atomic::Ordering;

use azalea_buf::{AzBuf, AzBufLimited, BufReadError};
use azalea_protocol_macros::ClientboundLoginPacket;

use crate::packets::RSA_LOGIN;

#[cfg(test)]
pub(crate) static RSA_LOGIN_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

const MAX_SERVER_KEY_LEN: u32 = 384;

#[derive(Clone, Debug, PartialEq, ClientboundLoginPacket)]
pub struct ClientboundKey {
    pub salt: i64,
    pub server_id: String,
    pub server_key: Vec<u8>,
    pub challenge: Vec<u8>,
    pub should_authenticate: bool,
}

impl AzBuf for ClientboundKey {
    fn azalea_read(buf: &mut Cursor<&[u8]>) -> Result<Self, BufReadError> {
        if RSA_LOGIN.load(Ordering::Relaxed) {
            Ok(Self {
                salt: 0,
                server_id: String::azalea_read_limited(buf, 20)?,
                server_key: Vec::<u8>::azalea_read_limited(buf, MAX_SERVER_KEY_LEN)?,
                challenge: Vec::<u8>::azalea_read(buf)?,
                should_authenticate: bool::azalea_read(buf)?,
            })
        } else {
            Ok(Self {
                salt: i64::azalea_read(buf)?,
                server_id: String::azalea_read_limited(buf, 20)?,
                server_key: Vec::<u8>::azalea_read_limited(buf, MAX_SERVER_KEY_LEN)?,
                challenge: Vec::new(),
                should_authenticate: bool::azalea_read(buf)?,
            })
        }
    }

    fn azalea_write(&self, buf: &mut impl Write) -> io::Result<()> {
        if RSA_LOGIN.load(Ordering::Relaxed) {
            self.server_id.azalea_write(buf)?;
            self.server_key.azalea_write(buf)?;
            self.challenge.azalea_write(buf)?;
            self.should_authenticate.azalea_write(buf)
        } else {
            self.salt.azalea_write(buf)?;
            self.server_id.azalea_write(buf)?;
            self.server_key.azalea_write(buf)?;
            self.should_authenticate.azalea_write(buf)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ResetFlag;
    impl Drop for ResetFlag {
        fn drop(&mut self) {
            RSA_LOGIN.store(false, Ordering::Relaxed);
        }
    }

    #[test]
    fn round_trip_both_modes() {
        let _lock = RSA_LOGIN_TEST_LOCK
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        let _reset = ResetFlag;

        let x25519_wire: Vec<u8> = [
            0, 0, 0, 0, 0, 0, 0, 42,
            3, b's', b'r', b'v',
            3, 1, 2, 3,
            1,
        ]
        .to_vec();
        let x25519_packet = ClientboundKey {
            salt: 42,
            server_id: "srv".to_owned(),
            server_key: vec![1, 2, 3],
            challenge: Vec::new(),
            should_authenticate: true,
        };
        let rsa_wire: Vec<u8> = [
            3, b's', b'r', b'v',
            2, 4, 5,
            3, 9, 8, 7,
            0,
        ]
        .to_vec();
        let rsa_packet = ClientboundKey {
            salt: 0,
            server_id: "srv".to_owned(),
            server_key: vec![4, 5],
            challenge: vec![9, 8, 7],
            should_authenticate: false,
        };

        RSA_LOGIN.store(false, Ordering::Relaxed);
        let x25519_parsed = ClientboundKey::azalea_read(&mut Cursor::new(&x25519_wire));
        let mut x25519_written = Vec::new();
        let x25519_write = x25519_packet.azalea_write(&mut x25519_written);

        RSA_LOGIN.store(true, Ordering::Relaxed);
        let rsa_parsed = ClientboundKey::azalea_read(&mut Cursor::new(&rsa_wire));
        let mut rsa_written = Vec::new();
        let rsa_write = rsa_packet.azalea_write(&mut rsa_written);

        RSA_LOGIN.store(false, Ordering::Relaxed);

        assert_eq!(x25519_parsed.unwrap(), x25519_packet);
        x25519_write.unwrap();
        assert_eq!(x25519_written, x25519_wire);

        assert_eq!(rsa_parsed.unwrap(), rsa_packet);
        rsa_write.unwrap();
        assert_eq!(rsa_written, rsa_wire);
    }

    #[test]
    fn server_key_longer_than_the_cap_is_rejected_in_both_modes() {
        let _lock = RSA_LOGIN_TEST_LOCK
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        let _reset = ResetFlag;

        let mut x25519_wire: Vec<u8> = vec![0, 0, 0, 0, 0, 0, 0, 42, 3, b's', b'r', b'v'];
        x25519_wire.extend_from_slice(&[0x81, 0x03]);
        x25519_wire.extend_from_slice(&[7; 385]);
        x25519_wire.push(1);

        RSA_LOGIN.store(false, Ordering::Relaxed);
        assert!(
            ClientboundKey::azalea_read(&mut Cursor::new(&x25519_wire)).is_err(),
            "X25519 mode must reject an over-cap server_key"
        );

        let mut rsa_wire: Vec<u8> = vec![3, b's', b'r', b'v'];
        rsa_wire.extend_from_slice(&[0x81, 0x03]);
        rsa_wire.extend_from_slice(&[7; 385]);
        rsa_wire.extend_from_slice(&[1, 9, 0]);

        RSA_LOGIN.store(true, Ordering::Relaxed);
        assert!(
            ClientboundKey::azalea_read(&mut Cursor::new(&rsa_wire)).is_err(),
            "RSA mode must reject an over-cap server_key"
        );

        let mut at_cap: Vec<u8> = vec![0, 0, 0, 0, 0, 0, 0, 42, 3, b's', b'r', b'v'];
        at_cap.extend_from_slice(&[0x80, 0x03]);
        at_cap.extend_from_slice(&[7; 384]);
        at_cap.push(1);
        RSA_LOGIN.store(false, Ordering::Relaxed);
        let parsed = ClientboundKey::azalea_read(&mut Cursor::new(&at_cap)).unwrap();
        assert_eq!(parsed.server_key.len(), 384);
    }
}
