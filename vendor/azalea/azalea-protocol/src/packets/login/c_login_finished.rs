use std::io::{self, Cursor, Write};

use azalea_auth::game_profile::GameProfile;
use azalea_buf::{AzBuf, BufReadError};
use azalea_protocol_macros::ClientboundLoginPacket;
use uuid::Uuid;

#[derive(ClientboundLoginPacket, Clone, Debug, PartialEq)]
pub struct ClientboundLoginFinished {
    pub game_profile: GameProfile,
    pub session_id: Uuid,
    pub options: u8,
}

impl AzBuf for ClientboundLoginFinished {
    fn azalea_read(buf: &mut Cursor<&[u8]>) -> Result<Self, BufReadError> {
        let game_profile = GameProfile::azalea_read(buf)?;
        let session_id = Uuid::azalea_read(buf)?;
        // 26.4 appends the options byte; older wires end at the session id.
        let options = if buf.get_ref().len() - buf.position() as usize > 0 {
            u8::azalea_read(buf)?
        } else {
            0
        };
        Ok(Self {
            game_profile,
            session_id,
            options,
        })
    }

    fn azalea_write(&self, buf: &mut impl Write) -> io::Result<()> {
        self.game_profile.azalea_write(buf)?;
        self.session_id.azalea_write(buf)?;
        self.options.azalea_write(buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_is_optional_on_read() {
        let packet = ClientboundLoginFinished {
            game_profile: GameProfile::new(
                Uuid::parse_str("6536bfed-8695-48fd-83a1-ecd24cf2a0fd").unwrap(),
                "Steve".to_owned(),
            ),
            session_id: Uuid::parse_str("f6ed3310-29b6-4524-a6c8-0d5b99b1b99f").unwrap(),
            options: 3,
        };
        let mut buf = Vec::new();
        packet.azalea_write(&mut buf).unwrap();
        assert_eq!(
            ClientboundLoginFinished::azalea_read(&mut Cursor::new(&buf)).unwrap(),
            packet
        );

        // Older wires have no options byte after the session id.
        buf.pop();
        let mut expected = packet.clone();
        expected.options = 0;
        assert_eq!(
            ClientboundLoginFinished::azalea_read(&mut Cursor::new(&buf)).unwrap(),
            expected
        );
    }
}
