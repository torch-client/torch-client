use std::hash::Hash;

use azalea_buf::AzBuf;
use azalea_protocol_macros::ClientboundLoginPacket;

#[derive(AzBuf, Clone, Debug, Hash, PartialEq, ClientboundLoginPacket)]
pub struct ClientboundSetupCompression {
    #[var]
    pub compression_threshold: i32,
}
