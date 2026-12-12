use azalea_buf::AzBuf;
use azalea_protocol_macros::ServerboundLoginPacket;

#[derive(AzBuf, Clone, Copy, Debug, PartialEq, Eq, ServerboundLoginPacket)]
pub struct ServerboundOptionsApplied;
