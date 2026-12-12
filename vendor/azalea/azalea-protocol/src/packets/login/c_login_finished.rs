use azalea_auth::game_profile::GameProfile;
use azalea_buf::AzBuf;
use azalea_protocol_macros::ClientboundLoginPacket;
use uuid::Uuid;

use crate::packets::login::c_apply_options::ConnectionOptions;

#[derive(AzBuf, ClientboundLoginPacket, Clone, Debug, PartialEq)]
pub struct ClientboundLoginFinished {
    pub game_profile: GameProfile,
    pub session_id: Uuid,
    pub options: ConnectionOptions,
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn options_is_required_on_read() {
        let packet = ClientboundLoginFinished {
            game_profile: GameProfile::new(
                Uuid::parse_str("6536bfed-8695-48fd-83a1-ecd24cf2a0fd").unwrap(),
                "Steve".to_owned(),
            ),
            session_id: Uuid::parse_str("f6ed3310-29b6-4524-a6c8-0d5b99b1b99f").unwrap(),
            options: ConnectionOptions { options: 3 },
        };
        let mut buf = Vec::new();
        packet.azalea_write(&mut buf).unwrap();
        assert_eq!(
            ClientboundLoginFinished::azalea_read(&mut Cursor::new(&buf)).unwrap(),
            packet
        );

        buf.pop();
        assert!(ClientboundLoginFinished::azalea_read(&mut Cursor::new(&buf)).is_err());
    }
}
