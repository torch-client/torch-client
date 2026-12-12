use azalea_buf::AzBuf;
use azalea_core::{direction::Direction, position::BlockPos};
use azalea_protocol_macros::ServerboundGamePacket;

#[derive(AzBuf, Clone, Debug, PartialEq, ServerboundGamePacket)]
pub struct ServerboundPlayerAction {
    pub action: Action,
    pub pos: BlockPos,
    pub direction: Direction,
    #[var]
    pub seq: u32,
}

#[derive(AzBuf, Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    StartDestroyBlock = 0,
    ChangeDestroyDirection = 1,
    AbortDestroyBlock = 2,
    StopDestroyBlock = 3,
    DropAllItems = 4,
    DropItem = 5,
    ReleaseUseItem = 6,
    CancelUseItem = 7,
    SwapItemWithOffhand = 8,
    Stab = 9,
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use azalea_buf::AzBuf;

    use super::*;

    #[test]
    fn test_read_write_stab_and_change_direction() {
        for (ordinal, action) in [(1u8, Action::ChangeDestroyDirection), (9, Action::Stab)] {
            let contents = [ordinal, 0, 0, 0, 0x40, 0, 0, 0x30, 0x02, 1, 5];
            let mut buf = Cursor::new(contents.as_slice());
            let packet = ServerboundPlayerAction::azalea_read(&mut buf).unwrap();
            assert_eq!(buf.position(), contents.len() as u64);
            assert_eq!(packet.action, action);
            assert_eq!(packet.pos, BlockPos::new(1, 2, 3));
            assert_eq!(packet.direction, Direction::Up);
            assert_eq!(packet.seq, 5);

            let mut out = Vec::new();
            packet.azalea_write(&mut out).unwrap();
            assert_eq!(out, contents);
        }
    }
}
