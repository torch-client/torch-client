use std::io::{self, Cursor, Write};

use azalea_buf::{AzBuf, BufReadError};
use azalea_protocol_macros::ClientboundLoginPacket;

#[derive(Clone, Copy, Debug, AzBuf, PartialEq, Eq)]
pub struct ConnectionOptions {
    pub options: u8,
}

impl ConnectionOptions {
    pub const ENCRYPTION: u8 = 1;
    pub const COMPRESSION: u8 = 2;

    pub fn encryption(self) -> bool {
        self.options & Self::ENCRYPTION != 0
    }

    pub fn compression(self) -> bool {
        self.options & Self::COMPRESSION != 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ClientboundLoginPacket)]
pub struct ClientboundApplyOptions {
    pub options: ConnectionOptions,
}

impl AzBuf for ClientboundApplyOptions {
    fn azalea_read(buf: &mut Cursor<&[u8]>) -> Result<Self, BufReadError> {
        Ok(Self {
            options: ConnectionOptions::azalea_read(buf)?,
        })
    }

    fn azalea_write(&self, buf: &mut impl Write) -> io::Result<()> {
        self.options.azalea_write(buf)
    }
}
