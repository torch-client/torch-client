use azalea_buf::AzBuf;
use azalea_protocol_macros::ClientboundLoginPacket;

#[derive(Clone, Debug, AzBuf, PartialEq, ClientboundLoginPacket)]
pub struct ClientboundKey {
    pub salt: i64,
    #[limit(20)]
    pub server_id: String,
    pub server_key: Vec<u8>,
    pub should_authenticate: bool,
}
