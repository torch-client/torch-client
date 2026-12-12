use azalea_buf::AzBuf;
use azalea_protocol_macros::ClientboundLoginPacket;

#[derive(Clone, Copy, Debug, Default, AzBuf, PartialEq, Eq)]
pub struct ConnectionOptions {
    pub options: u8,
}

#[derive(Clone, Copy, Debug, AzBuf, PartialEq, Eq, ClientboundLoginPacket)]
pub struct ClientboundApplyOptions {
    pub options: ConnectionOptions,
}
