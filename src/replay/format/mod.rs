pub(crate) mod mcpr;
pub(crate) mod torch;

use std::io::{self, Read};
use std::sync::Arc;

pub(crate) const BLOCK_BYTES: usize = 256 * 1024;
pub(crate) const BLOCK_MS: u32 = 1000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Mcpr,
    Torch,
}

impl Kind {
    pub(crate) fn extension(self) -> &'static str {
        match self {
            Kind::Mcpr => "mcpr",
            Kind::Torch => "torchreplay",
        }
    }

    pub(crate) fn of_name(name: &str) -> Option<Kind> {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".mcpr") {
            Some(Kind::Mcpr)
        } else if lower.ends_with(".torchreplay") {
            Some(Kind::Torch)
        } else {
            None
        }
    }

    #[inline]
    pub(crate) fn append(self, block: &mut Vec<u8>, prev_ms: &mut u32, t_ms: u32, frame: &[u8]) {
        match self {
            Kind::Mcpr => {
                block.extend_from_slice(&(t_ms as i32).to_be_bytes());
                block.extend_from_slice(&(frame.len() as i32).to_be_bytes());
            }
            Kind::Torch => {
                crate::util::wire::write_varint(block, t_ms.saturating_sub(*prev_ms) as i32);
                crate::util::wire::write_varint(block, frame.len() as i32);
            }
        }
        block.extend_from_slice(frame);
        *prev_ms = t_ms;
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Meta {
    pub singleplayer: bool,
    pub server_name: String,
    pub duration_ms: u32,
    pub date_ms: u64,
    pub mc_version: String,
    pub protocol: i32,
    pub generator: String,
    pub self_id: i32,
}

const FILE_FORMAT_VERSION: i32 = 14;

impl Meta {
    pub(crate) fn to_json(&self, format: &str) -> String {
        serde_json::json!({
            "singleplayer": self.singleplayer,
            "serverName": self.server_name,
            "customServerName": self.server_name,
            "duration": self.duration_ms,
            "date": self.date_ms,
            "mcversion": self.mc_version,
            "fileFormat": format,
            "fileFormatVersion": FILE_FORMAT_VERSION,
            "protocol": self.protocol,
            "generator": self.generator,
            "selfId": self.self_id,
            "players": [],
        })
        .to_string()
    }

    pub(crate) fn from_json(text: &str) -> Result<Meta, String> {
        let v: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let s = |k: &str| {
            v.get(k)
                .and_then(|x| x.as_str())
                .unwrap_or_default()
                .to_owned()
        };
        let n = |k: &str| v.get(k).and_then(|x| x.as_i64()).unwrap_or(0);
        let server = match s("customServerName") {
            name if !name.is_empty() => name,
            _ => s("serverName"),
        };
        Ok(Meta {
            singleplayer: v
                .get("singleplayer")
                .and_then(|x| x.as_bool())
                .unwrap_or(false),
            server_name: server,
            duration_ms: n("duration").clamp(0, u32::MAX as i64) as u32,
            date_ms: n("date").max(0) as u64,
            mc_version: s("mcversion"),
            protocol: n("protocol") as i32,
            generator: s("generator"),
            self_id: v.get("selfId").and_then(|x| x.as_i64()).unwrap_or(-1) as i32,
        })
    }

    pub(crate) fn new(server_name: String, singleplayer: bool) -> Meta {
        Meta {
            singleplayer,
            server_name,
            duration_ms: 0,
            date_ms: crate::platform::time::unix_ms(),
            mc_version: azalea_protocol::packets::VERSION_NAME.to_owned(),
            protocol: azalea_protocol::packets::PROTOCOL_VERSION,
            generator: "Torch Client".to_owned(),
            self_id: -1,
        }
    }
}

#[derive(Clone)]
pub(crate) enum Backing {
    #[cfg(not(target_arch = "wasm32"))]
    File(std::path::PathBuf),
    Memory(Arc<[u8]>),
}

pub(crate) type Range = Box<dyn Read + Send>;

impl Backing {
    pub(crate) fn len(&self) -> io::Result<u64> {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Backing::File(path) => Ok(std::fs::metadata(path)?.len()),
            Backing::Memory(bytes) => Ok(bytes.len() as u64),
        }
    }

    pub(crate) fn range(&self, start: u64, len: u64) -> io::Result<Range> {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Backing::File(path) => {
                use std::io::{Seek, SeekFrom};
                let mut file = std::fs::File::open(path)?;
                file.seek(SeekFrom::Start(start))?;
                Ok(Box::new(
                    io::BufReader::with_capacity(64 * 1024, file).take(len),
                ))
            }
            Backing::Memory(bytes) => {
                let mut cursor = io::Cursor::new(Arc::clone(bytes));
                cursor.set_position(start);
                Ok(Box::new(cursor.take(len)))
            }
        }
    }

    pub(crate) fn read_at(&self, start: u64, len: usize) -> io::Result<Vec<u8>> {
        let mut out = vec![0u8; len];
        self.range(start, len as u64)?.read_exact(&mut out)?;
        Ok(out)
    }
}

pub(crate) trait Source: Send {
    fn read(&mut self, frame: &mut Vec<u8>) -> io::Result<Option<u32>>;

    fn next(&mut self, frame: &mut Vec<u8>) -> io::Result<Option<u32>> {
        match self.read(frame) {
            Err(e) if truncated(&e) => Ok(None),
            r => r,
        }
    }
}

pub(crate) struct Opened {
    pub kind: Kind,
    pub meta: Meta,
    pub chunk_ends: Option<Vec<u32>>,
    backing: Backing,
    frames: (u64, u64),
}

impl Opened {
    pub(crate) fn frames(&self) -> io::Result<Box<dyn Source>> {
        let (start, len) = self.frames;
        let range = self.backing.range(start, len)?;
        Ok(match self.kind {
            Kind::Mcpr => Box::new(mcpr::Frames::new(range)),
            Kind::Torch => Box::new(torch::Frames::new(range)),
        })
    }
}

pub(crate) fn peek_meta(backing: &Backing, kind: Kind) -> Result<Option<Meta>, String> {
    match kind {
        Kind::Mcpr => mcpr::open(backing.clone()).map(|o| Some(o.meta)),
        Kind::Torch => torch::peek_meta(backing),
    }
}

pub(crate) fn open(backing: Backing, kind: Kind) -> Result<Opened, String> {
    match kind {
        Kind::Mcpr => mcpr::open(backing),
        Kind::Torch => torch::open(backing),
    }
}

pub(crate) trait Encoder: Send {
    fn block(&mut self, raw: &[u8], start_ms: u32, end_ms: u32) -> Result<(), String>;
    fn finish(self: Box<Self>, meta: &Meta, chunk_ends: &[u32]) -> Result<Finished, String>;
}

pub(crate) struct Finished {
    pub size: u64,
    pub bytes: Option<Vec<u8>>,
}

pub(crate) fn encoder(
    kind: Kind,
    path: Option<&std::path::Path>,
) -> Result<Box<dyn Encoder>, String> {
    match kind {
        Kind::Mcpr => Ok(Box::new(mcpr::Encoder::new(path)?)),
        Kind::Torch => Ok(Box::new(torch::Encoder::new(path)?)),
    }
}

pub(crate) fn level() -> flate2::Compression {
    if cfg!(target_arch = "wasm32") {
        flate2::Compression::fast()
    } else {
        flate2::Compression::default()
    }
}

pub(crate) enum Out {
    #[cfg(not(target_arch = "wasm32"))]
    File(io::BufWriter<std::fs::File>),
    Memory(Vec<u8>),
}

impl Out {
    #[cfg_attr(target_arch = "wasm32", allow(unused_variables))]
    pub(crate) fn create(path: Option<&std::path::Path>) -> Result<Out, String> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = path {
            let file =
                std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
            return Ok(Out::File(io::BufWriter::with_capacity(256 * 1024, file)));
        }
        Ok(Out::Memory(Vec::new()))
    }
}

impl io::Write for Out {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Out::File(f) => f.write(buf),
            Out::Memory(v) => v.write(buf),
        }
    }

    fn write_all(&mut self, buf: &[u8]) -> io::Result<()> {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Out::File(f) => f.write_all(buf),
            Out::Memory(v) => v.write_all(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Out::File(f) => f.flush(),
            Out::Memory(_) => Ok(()),
        }
    }
}

pub(crate) fn read_full(r: &mut impl Read, buf: &mut [u8]) -> io::Result<bool> {
    let mut got = 0;
    while got < buf.len() {
        match r.read(&mut buf[got..]) {
            Ok(0) if got == 0 => return Ok(false),
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => got += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(true)
}

pub(crate) fn truncated(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::UnexpectedEof
}
