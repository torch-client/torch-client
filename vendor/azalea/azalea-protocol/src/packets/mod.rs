pub mod common;
pub mod config;
pub mod game;
pub mod handshake;
pub mod login;
pub mod status;

use std::io::{self, Cursor, Write};
use std::sync::atomic::AtomicBool;

use azalea_buf::{AzBuf, AzBufVar, BufReadError, BufReadErrorRepr};

use crate::read::ReadPacketError;

pub const PROTOCOL_VERSION: i32 = 778;
pub const VERSION_NAME: &str = "26.4";

/// Whether login uses the pre-26.4 RSA key exchange instead of the 26.4
/// X25519 exchange. Set by clients whose session protocol is < 778 before
/// connecting; defaults to `false` (X25519).
pub static RSA_LOGIN: std::sync::atomic::AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ConnectionProtocol {
    Handshake = -1,
    Game = 0,
    Status = 1,
    Login = 2,
    Configuration = 3,
}

impl ConnectionProtocol {
    #[must_use]
    pub fn from_i32(i: i32) -> Option<Self> {
        match i {
            -1 => Some(ConnectionProtocol::Handshake),
            0 => Some(ConnectionProtocol::Game),
            1 => Some(ConnectionProtocol::Status),
            2 => Some(ConnectionProtocol::Login),
            3 => Some(ConnectionProtocol::Configuration),
            _ => None,
        }
    }
}

pub trait ProtocolPacket
where
    Self: Sized,
{
    const PHASE: ConnectionProtocol;

    fn id(&self) -> u32;

    fn name(&self) -> &'static str;

    fn read(id: u32, buf: &mut Cursor<&[u8]>) -> Result<Self, Box<ReadPacketError>>;

    fn write(&self, buf: &mut impl Write) -> io::Result<()>;
}

pub trait Packet<Protocol> {
    fn into_variant(self) -> Protocol;
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ClientIntention {
    Status = 1,
    Login = 2,
    Transfer = 3,
}

impl TryFrom<i32> for ClientIntention {
    type Error = ();

    fn try_from(value: i32) -> Result<Self, Self::Error> {
        match value {
            1 => Ok(ClientIntention::Status),
            2 => Ok(ClientIntention::Login),
            3 => Ok(ClientIntention::Transfer),
            _ => Err(()),
        }
    }
}

impl From<ClientIntention> for ConnectionProtocol {
    fn from(intention: ClientIntention) -> Self {
        match intention {
            ClientIntention::Status => ConnectionProtocol::Status,
            ClientIntention::Login | ClientIntention::Transfer => ConnectionProtocol::Login,
        }
    }
}

impl AzBuf for ClientIntention {
    fn azalea_read(buf: &mut Cursor<&[u8]>) -> Result<Self, BufReadError> {
        let id = i32::azalea_read_var(buf)?;
        id.try_into()
            .map_err(|_| BufReadErrorRepr::UnexpectedEnumVariant { id }.into())
    }
    fn azalea_write(&self, buf: &mut impl Write) -> io::Result<()> {
        (*self as i32).azalea_write_var(buf)
    }
}
