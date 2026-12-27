#![allow(clippy::redundant_field_names, reason = "Triggered by `Error` derive")]

mod extra;
mod primitives;

use std::{
    backtrace::Backtrace,
    io::{self, Cursor, Write},
};

use thiserror::Error;
use tracing::warn;

pub trait AzBuf
where
    Self: Sized,
{
    fn azalea_read(buf: &mut Cursor<&[u8]>) -> Result<Self, BufReadError>;
    fn azalea_write(&self, buf: &mut impl Write) -> io::Result<()>;
}

pub trait AzBufVar
where
    Self: Sized,
{
    fn azalea_read_var(buf: &mut Cursor<&[u8]>) -> Result<Self, BufReadError>;
    fn azalea_write_var(&self, buf: &mut impl Write) -> io::Result<()>;
}

pub trait AzBufLimited
where
    Self: Sized,
{
    fn azalea_read_limited(buf: &mut Cursor<&[u8]>, limit: u32) -> Result<Self, BufReadError>;
}

#[derive(Debug, Error)]
pub enum BufReadErrorRepr {
    #[error("Invalid VarInt")]
    InvalidVarInt,
    #[error("Invalid VarLong")]
    InvalidVarLong,
    #[error("Error reading bytes")]
    CouldNotReadBytes,
    #[error(
        "The received encoded string buffer length is longer than maximum allowed ({length} > {max_length})"
    )]
    StringLengthTooLong { length: u32, max_length: u32 },
    #[error("The received Vec length is longer than maximum allowed ({length} > {max_length})")]
    VecLengthTooLong { length: u32, max_length: u32 },
    #[error("{source}")]
    Io {
        #[from]
        source: io::Error,
    },
    #[error("Invalid UTF-8: {bytes:?} (lossy: {lossy:?})")]
    InvalidUtf8 { bytes: Vec<u8>, lossy: String },
    #[error("Unexpected enum variant {id}")]
    UnexpectedEnumVariant { id: i32 },
    #[error("Unexpected enum variant {id}")]
    UnexpectedStringEnumVariant { id: String },
    #[error("Tried to read {attempted_read} bytes but there were only {actual_read}")]
    UnexpectedEof {
        attempted_read: usize,
        actual_read: usize,
    },
    #[error("{0}")]
    Custom(String),
    #[cfg(feature = "serde_json")]
    #[error("{source}")]
    Deserialization {
        #[from]
        source: serde_json::Error,
    },
    #[error("{source}")]
    Nbt {
        #[from]
        source: simdnbt::Error,
    },
    #[error("{source}")]
    DeserializeNbt {
        #[from]
        source: simdnbt::DeserializeError,
    },
}

#[derive(Debug, Error)]
#[error("{source}")]
pub struct BufReadError {
    #[from]
    pub source: BufReadErrorRepr,
    #[backtrace]
    backtrace: Box<Backtrace>,
}
impl BufReadError {
    pub fn custom(message: impl Into<String>) -> Self {
        Self::from(BufReadErrorRepr::Custom(message.into()))
    }
}
macro_rules! buf_read_error_from_impl {
    ($t: ty) => {
        impl From<$t> for BufReadError {
            fn from(e: $t) -> Self {
                Self::from(BufReadErrorRepr::from(e))
            }
        }
    };
}
buf_read_error_from_impl!(io::Error);
#[cfg(feature = "serde_json")]
buf_read_error_from_impl!(serde_json::Error);
buf_read_error_from_impl!(simdnbt::Error);
buf_read_error_from_impl!(simdnbt::DeserializeError);

pub(crate) fn read_bytes<'a>(
    buf: &'a mut Cursor<&[u8]>,
    length: usize,
) -> Result<&'a [u8], BufReadError> {
    let max_length = buf.get_ref().len() - buf.position() as usize;
    if length > max_length {
        warn!("requested buf length {length} exceeds max length {max_length}");
        return Err(BufReadErrorRepr::UnexpectedEof {
            attempted_read: length,
            actual_read: max_length,
        }
        .into());
    }
    let initial_position = buf.position() as usize;
    buf.set_position(buf.position() + length as u64);
    let data = &buf.get_ref()[initial_position..initial_position + length];
    Ok(data)
}

pub(crate) fn read_utf_with_len<'a>(
    buf: &'a mut Cursor<&[u8]>,
    max_length: u32,
) -> Result<&'a str, BufReadError> {
    let length = u32::azalea_read_var(buf)?;
    if length > max_length * 4 {
        warn!("string length {length} exceeds max length {max_length}");
        return Err(BufReadErrorRepr::StringLengthTooLong {
            length,
            max_length: max_length * 4,
        }
        .into());
    }

    let buffer = read_bytes(buf, length as usize)?;
    let string = std::str::from_utf8(buffer).map_err(|_| BufReadErrorRepr::InvalidUtf8 {
        bytes: buffer.to_vec(),
        lossy: String::from_utf8_lossy(buffer).to_string(),
    })?;
    if string.len() > length as usize {
        return Err(BufReadErrorRepr::StringLengthTooLong { length, max_length }.into());
    }

    Ok(string)
}

pub(crate) fn write_utf_with_len(
    buf: &mut impl Write,
    string: &str,
    max_len: u32,
) -> io::Result<()> {
    if string.len() > max_len as usize {
        let length = string.encode_utf16().count();
        if length > max_len as usize {
            return Err(io::Error::other(format!(
                "String too big (was {length} characters, max {max_len})"
            )));
        }
    }
    (string.len() as u32).azalea_write_var(buf)?;
    buf.write_all(string.as_bytes())
}
