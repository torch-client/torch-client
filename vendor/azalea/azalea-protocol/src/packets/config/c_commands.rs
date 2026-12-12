use azalea_buf::AzBuf;
use azalea_protocol_macros::ClientboundConfigPacket;

// Vanilla registers the same `ClientboundCommandsPacket.STREAM_CODEC`
// (CommonPacketTypes.CLIENTBOUND_COMMANDS) in both ConfigurationProtocols
// and GameProtocols, so this shares the game-phase entry types.
use crate::packets::game::c_commands::BrigadierNodeStub;

#[derive(AzBuf, ClientboundConfigPacket, Clone, Debug, PartialEq)]
pub struct ClientboundCommands {
    pub entries: Vec<BrigadierNodeStub>,
    #[var]
    pub root_index: u32,
}
