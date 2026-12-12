use std::io::{self, Cursor, Write};
use std::sync::atomic::Ordering;

use azalea_buf::{AzBuf, BufReadError};
use azalea_protocol_macros::ServerboundLoginPacket;

use crate::packets::RSA_LOGIN;

#[derive(Clone, Debug, PartialEq, ServerboundLoginPacket)]
pub struct ServerboundKey {
    pub client_key: Vec<u8>,
    pub signature: [u8; 32],
    /// RSA-mode encrypted challenge; empty in X25519 mode.
    pub encrypted_challenge: Vec<u8>,
}

impl AzBuf for ServerboundKey {
    fn azalea_read(buf: &mut Cursor<&[u8]>) -> Result<Self, BufReadError> {
        if RSA_LOGIN.load(Ordering::Relaxed) {
            Ok(Self {
                client_key: Vec::<u8>::azalea_read(buf)?,
                signature: [0; 32],
                encrypted_challenge: Vec::<u8>::azalea_read(buf)?,
            })
        } else {
            Ok(Self {
                client_key: Vec::<u8>::azalea_read(buf)?,
                signature: <[u8; 32]>::azalea_read(buf)?,
                encrypted_challenge: Vec::new(),
            })
        }
    }

    fn azalea_write(&self, buf: &mut impl Write) -> io::Result<()> {
        if RSA_LOGIN.load(Ordering::Relaxed) {
            self.client_key.azalea_write(buf)?;
            self.encrypted_challenge.azalea_write(buf)
        } else {
            self.client_key.azalea_write(buf)?;
            self.signature.azalea_write(buf)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packets::login::c_key::RSA_LOGIN_TEST_LOCK;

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

        let mut x25519_wire: Vec<u8> = vec![2, 10, 11]; // client_key
        x25519_wire.extend_from_slice(&[7; 32]); // signature, no length prefix
        let x25519_packet = ServerboundKey {
            client_key: vec![10, 11],
            signature: [7; 32],
            encrypted_challenge: Vec::new(),
        };
        let rsa_wire: Vec<u8> = vec![2, 10, 11, 3, 12, 13, 14]; // client_key, encrypted_challenge
        let rsa_packet = ServerboundKey {
            client_key: vec![10, 11],
            signature: [0; 32],
            encrypted_challenge: vec![12, 13, 14],
        };

        RSA_LOGIN.store(false, Ordering::Relaxed);
        let x25519_parsed = ServerboundKey::azalea_read(&mut Cursor::new(&x25519_wire));
        let mut x25519_written = Vec::new();
        let x25519_write = x25519_packet.azalea_write(&mut x25519_written);

        RSA_LOGIN.store(true, Ordering::Relaxed);
        let rsa_parsed = ServerboundKey::azalea_read(&mut Cursor::new(&rsa_wire));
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
}
