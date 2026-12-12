use std::io::{self, Cursor, Write};

use azalea_buf::{AzBuf, BufReadError};
use azalea_protocol_macros::ServerboundLoginPacket;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ServerboundLoginPacket)]
pub struct ServerboundOptionsApplied;

impl AzBuf for ServerboundOptionsApplied {
    fn azalea_read(_buf: &mut Cursor<&[u8]>) -> Result<Self, BufReadError> {
        Ok(Self)
    }

    fn azalea_write(&self, _buf: &mut impl Write) -> io::Result<()> {
        Ok(())
    }
}
