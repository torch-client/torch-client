use std::io::{self, Cursor, Write};

use azalea_buf::{AzBuf, BufReadError, BufReadErrorRepr};
use azalea_protocol_macros::ClientboundGamePacket;
use azalea_core::entity_id::MinecraftEntityId;

#[derive(AzBuf, ClientboundGamePacket, Clone, Debug, PartialEq)]
pub struct ClientboundAnimate {
    #[var]
    pub id: MinecraftEntityId,
    pub action: AnimationAction,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AnimationAction {
    WakeUp = 0,
    CriticalHit = 1,
    MagicCriticalHit = 2,
}

impl AzBuf for AnimationAction {
    fn azalea_read(buf: &mut Cursor<&[u8]>) -> Result<Self, BufReadError> {
        let id = u8::azalea_read(buf)?;
        Ok(match id {
            0 => AnimationAction::WakeUp,
            1 => AnimationAction::CriticalHit,
            2 => AnimationAction::MagicCriticalHit,
            _ => return Err(BufReadErrorRepr::UnexpectedEnumVariant { id: id as i32 }.into()),
        })
    }
    fn azalea_write(&self, buf: &mut impl Write) -> io::Result<()> {
        (*self as u8).azalea_write(buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_read_write_magic_critical_hit() {
        let contents = [0xAC, 0x02, 2];
        let mut buf = Cursor::new(contents.as_slice());
        let packet = ClientboundAnimate::azalea_read(&mut buf).unwrap();
        assert_eq!(buf.position(), contents.len() as u64);
        assert_eq!(packet.id, MinecraftEntityId(300));
        assert_eq!(packet.action, AnimationAction::MagicCriticalHit);

        let mut out = Vec::new();
        packet.azalea_write(&mut out).unwrap();
        assert_eq!(out, contents);
    }
}
