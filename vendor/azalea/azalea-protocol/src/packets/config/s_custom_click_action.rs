use std::io::{self, Cursor, Write};

use azalea_buf::{AzBuf, AzBufVar, BufReadError};
use azalea_protocol_macros::ServerboundConfigPacket;
use azalea_registry::identifier::Identifier;
use simdnbt::owned::NbtTag;

#[derive(Clone, Debug, PartialEq, ServerboundConfigPacket)]
pub struct ServerboundCustomClickAction {
    pub id: Identifier,
    pub payload: Option<NbtTag>,
}

impl AzBuf for ServerboundCustomClickAction {
    fn azalea_read(buf: &mut Cursor<&[u8]>) -> Result<Self, BufReadError> {
        let id = Identifier::azalea_read(buf)?;
        let data = Vec::<u8>::azalea_read(buf)?;
        let payload = if data.is_empty() {
            None
        } else {
            simdnbt::owned::read_optional_tag(&mut Cursor::new(&data[..]))
                .map_err(simdnbt::Error::from)?
        };
        Ok(Self { id, payload })
    }

    fn azalea_write(&self, buf: &mut impl Write) -> io::Result<()> {
        self.id.azalea_write(buf)?;
        let mut data = Vec::new();
        match &self.payload {
            Some(tag) => tag.write(&mut data),
            None => data.push(0),
        }
        (data.len() as u32).azalea_write_var(buf)?;
        buf.write_all(&data)
    }
}
