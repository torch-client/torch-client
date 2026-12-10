use azalea_buf::AzBuf;
use azalea_core::position::BlockPos;
use azalea_protocol_macros::ServerboundGamePacket;

#[derive(AzBuf, Clone, Debug, PartialEq, ServerboundGamePacket)]
pub struct ServerboundSignUpdate {
    pub pos: BlockPos,
    pub lines: [String; 4],
    pub is_front_text: bool,
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use azalea_buf::AzBuf;

    use super::*;

    #[test]
    fn test_read_write_front_text() {
        let contents = [
            0, 0, 0, 0x40, 0, 0, 0x30, 0x02,
            1, b'a', 0, 2, b'b', b'c', 0,
            1,
        ];
        let mut buf = Cursor::new(contents.as_slice());
        let packet = ServerboundSignUpdate::azalea_read(&mut buf).unwrap();
        assert_eq!(buf.position(), contents.len() as u64);
        assert_eq!(packet.pos, BlockPos::new(1, 2, 3));
        assert_eq!(packet.lines, ["a", "", "bc", ""]);
        assert!(packet.is_front_text);

        let mut out = Vec::new();
        packet.azalea_write(&mut out).unwrap();
        assert_eq!(out, contents);
    }
}
