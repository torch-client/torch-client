use std::io::{self, BufReader, Read, Write};

use flate2::write::DeflateEncoder;

use super::{Backing, Meta, Opened, Out, Range};
use crate::util::zip;

const RECORDING: &str = "recording.tmcpr";
const META: &str = "metaData.json";

const MAX_FRAME: usize = 8 * 1024 * 1024;

pub(crate) struct Frames {
    r: BufReader<Box<dyn Read + Send>>,
}

impl Frames {
    pub(crate) fn new(range: Range) -> Frames {
        let inflated: Box<dyn Read + Send> = Box::new(flate2::read::DeflateDecoder::new(range));
        Frames {
            r: BufReader::with_capacity(64 * 1024, inflated),
        }
    }

    fn read(&mut self, frame: &mut Vec<u8>) -> io::Result<Option<u32>> {
        let mut head = [0u8; 8];
        if !super::read_full(&mut self.r, &mut head)? {
            return Ok(None);
        }
        let t = i32::from_be_bytes(head[0..4].try_into().unwrap());
        let len = i32::from_be_bytes(head[4..8].try_into().unwrap());
        if t < 0 || len < 0 || len as usize > MAX_FRAME {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "a damaged record",
            ));
        }
        frame.clear();
        frame.resize(len as usize, 0);
        self.r.read_exact(frame)?;
        Ok(Some(t as u32))
    }
}

impl super::Source for Frames {
    fn next(&mut self, frame: &mut Vec<u8>) -> io::Result<Option<u32>> {
        match self.read(frame) {
            Err(e) if super::truncated(&e) => Ok(None),
            r => r,
        }
    }
}

pub(crate) fn open(backing: Backing) -> Result<Opened, String> {
    let (entries, meta_bytes, start) = match &backing {
        #[cfg(not(target_arch = "wasm32"))]
        Backing::File(path) => {
            let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
            let entries = zip::entries_in(&mut file)?;
            let meta = entries
                .iter()
                .find(|e| e.name == META)
                .map(|e| zip::read_in(&mut file, e))
                .transpose()?;
            let start = match entries.iter().find(|e| e.name == RECORDING) {
                Some(e) => Some(zip::data_start_in(&mut file, e)?),
                None => None,
            };
            (entries, meta, start)
        }
        Backing::Memory(bytes) => {
            let entries = zip::entries(bytes)?;
            let meta = entries
                .iter()
                .find(|e| e.name == META)
                .map(|e| zip::read(bytes, e))
                .transpose()?;
            let start = match entries.iter().find(|e| e.name == RECORDING) {
                Some(e) => Some(zip::data_start(bytes, e)? as u64),
                None => None,
            };
            (entries, meta, start)
        }
    };
    let recording = entries
        .iter()
        .find(|e| e.name == RECORDING)
        .ok_or_else(|| format!("no {RECORDING} in the archive"))?;
    if !recording.deflated()? {
        return Err(format!(
            "{RECORDING} is stored uncompressed, which this reader does not take"
        ));
    }
    let meta = match meta_bytes {
        Some(bytes) => Meta::from_json(&String::from_utf8_lossy(&bytes))?,
        None => Meta::default(),
    };
    Ok(Opened {
        kind: super::Kind::Mcpr,
        meta,
        chunk_ends: None,
        frames: (start.unwrap_or(0), recording.stored_len()),
        backing,
    })
}

pub(crate) fn open_part(backing: Backing) -> Result<Opened, String> {
    let len = backing.len().map_err(|e| e.to_string())?;
    Ok(Opened {
        kind: super::Kind::Mcpr,
        meta: Meta::default(),
        chunk_ends: None,
        frames: (0, len),
        backing,
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn part_path(path: &std::path::Path) -> std::path::PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    path.with_file_name(name)
}

pub(crate) struct Encoder {
    deflate: DeflateEncoder<Out>,
    crc: flate2::Crc,
    raw_len: u64,
    #[cfg(not(target_arch = "wasm32"))]
    target: Option<std::path::PathBuf>,
}

impl Encoder {
    #[cfg_attr(target_arch = "wasm32", allow(unused_variables))]
    pub(crate) fn new(path: Option<&std::path::Path>) -> Result<Encoder, String> {
        #[cfg(not(target_arch = "wasm32"))]
        let part = path.map(part_path);
        #[cfg(not(target_arch = "wasm32"))]
        let out = Out::create(part.as_deref())?;
        #[cfg(target_arch = "wasm32")]
        let out = Out::create(None)?;
        Ok(Encoder {
            deflate: DeflateEncoder::new(out, super::level()),
            crc: flate2::Crc::new(),
            raw_len: 0,
            #[cfg(not(target_arch = "wasm32"))]
            target: path.map(|p| p.to_path_buf()),
        })
    }
}

impl super::Encoder for Encoder {
    fn block(&mut self, raw: &[u8], _start_ms: u32, _end_ms: u32) -> Result<(), String> {
        self.crc.update(raw);
        self.raw_len += raw.len() as u64;
        self.deflate.write_all(raw).map_err(|e| e.to_string())?;
        self.deflate.flush().map_err(|e| e.to_string())
    }

    fn finish(
        self: Box<Self>,
        meta: &Meta,
        _chunk_ends: &[u32],
    ) -> Result<super::Finished, String> {
        let this = *self;
        let crc = this.crc.sum();
        let raw_len = this.raw_len;
        let out = this.deflate.finish().map_err(|e| e.to_string())?;
        let meta_json = meta.to_json("MCPR");
        match out {
            #[cfg(not(target_arch = "wasm32"))]
            Out::File(file) => {
                let file = file.into_inner().map_err(|e| e.to_string())?;
                file.sync_all().map_err(|e| e.to_string())?;
                drop(file);
                let target = this.target.ok_or("no target path")?;
                let part = part_path(&target);
                let packed_len = std::fs::metadata(&part).map_err(|e| e.to_string())?.len();
                let mut packed =
                    BufReader::new(std::fs::File::open(&part).map_err(|e| e.to_string())?);
                let dest = std::fs::File::create(&target)
                    .map_err(|e| format!("{}: {e}", target.display()))?;
                let mut zip = zip::Writer::new(io::BufWriter::with_capacity(256 * 1024, dest));
                zip.add_packed(RECORDING, &mut packed, packed_len, raw_len, crc)?;
                zip.add(META, meta_json.as_bytes())?;
                let (_, size) = zip.finish()?;
                let _ = std::fs::remove_file(&part);
                Ok(super::Finished { size, bytes: None })
            }
            Out::Memory(packed) => {
                let mut zip = zip::Writer::new(Vec::with_capacity(packed.len() + 4096));
                zip.add_packed(
                    RECORDING,
                    &mut packed.as_slice(),
                    packed.len() as u64,
                    raw_len,
                    crc,
                )?;
                zip.add(META, meta_json.as_bytes())?;
                let (bytes, size) = zip.finish()?;
                Ok(super::Finished {
                    size,
                    bytes: Some(bytes),
                })
            }
        }
    }
}
