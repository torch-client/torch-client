use std::io::{self, Read, Write};

use super::{Backing, Meta, Opened, Out, Range};

const MAGIC: &[u8; 4] = b"TRPL";
const END_MAGIC: &[u8; 4] = b"TRPE";
const VERSION: u8 = 1;
const HEADER: u64 = 5;
const TRAILER: u64 = 12;
const MAX_BLOCK: u32 = 64 * 1024 * 1024;

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}

struct BlockHead {
    raw_len: u32,
    packed_len: u32,
    start_ms: u32,
    end_ms: u32,
}

fn read_head(r: &mut impl Read) -> io::Result<Option<BlockHead>> {
    let mut first = [0u8; 4];
    if !super::read_full(r, &mut first)? {
        return Ok(None);
    }
    let raw_len = u32::from_le_bytes(first);
    if raw_len == 0 {
        return Ok(None);
    }
    let mut rest = [0u8; 12];
    r.read_exact(&mut rest)?;
    let head = BlockHead {
        raw_len,
        packed_len: u32_at(&rest, 0),
        start_ms: u32_at(&rest, 4),
        end_ms: u32_at(&rest, 8),
    };
    if head.raw_len > MAX_BLOCK || head.packed_len > MAX_BLOCK {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "a damaged block",
        ));
    }
    Ok(Some(head))
}

pub(crate) struct Frames {
    r: Range,
    packed: Vec<u8>,
    block: Vec<u8>,
    pos: usize,
    prev_ms: u32,
}

impl Frames {
    pub(crate) fn new(r: Range) -> Frames {
        Frames {
            r,
            packed: Vec::new(),
            block: Vec::new(),
            pos: 0,
            prev_ms: 0,
        }
    }

    fn next_block(&mut self) -> io::Result<bool> {
        let Some(head) = read_head(&mut self.r)? else {
            return Ok(false);
        };
        self.packed.clear();
        self.packed.resize(head.packed_len as usize, 0);
        self.r.read_exact(&mut self.packed)?;
        self.block.clear();
        self.block.reserve(head.raw_len as usize);
        flate2::read::DeflateDecoder::new(self.packed.as_slice())
            .take(u64::from(head.raw_len) + 1)
            .read_to_end(&mut self.block)?;
        if self.block.len() != head.raw_len as usize {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "a block inflates to the wrong size",
            ));
        }
        self.pos = 0;
        self.prev_ms = head.start_ms;
        Ok(true)
    }

    fn read(&mut self, frame: &mut Vec<u8>) -> io::Result<Option<u32>> {
        while self.pos >= self.block.len() {
            if !self.next_block()? {
                return Ok(None);
            }
        }
        let bad = || io::Error::new(io::ErrorKind::InvalidData, "a damaged frame");
        let rest = &self.block[self.pos..];
        let (dt, a) = super::super::classes::read_varint(rest).ok_or_else(bad)?;
        let (len, b) = super::super::classes::read_varint(&rest[a..]).ok_or_else(bad)?;
        let start = a + b;
        let body = rest.get(start..start + len as usize).ok_or_else(bad)?;
        frame.clear();
        frame.extend_from_slice(body);
        self.pos += start + len as usize;
        self.prev_ms = self.prev_ms.saturating_add(dt);
        Ok(Some(self.prev_ms))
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
    let e = |e: io::Error| e.to_string();
    let len = backing.len().map_err(e)?;
    if len < HEADER {
        return Err("the file is too short to be a replay".into());
    }
    let head = backing.read_at(0, HEADER as usize).map_err(e)?;
    if &head[0..4] != MAGIC {
        return Err("not a .torchreplay file".into());
    }
    if head[4] != VERSION {
        return Err(format!(
            "replay format version {} is newer than this client reads",
            head[4]
        ));
    }
    if len >= HEADER + TRAILER {
        let trailer = backing
            .read_at(len - TRAILER, TRAILER as usize)
            .map_err(e)?;
        if &trailer[8..12] == END_MAGIC {
            let footer_at = u64::from_le_bytes(trailer[0..8].try_into().unwrap());
            if footer_at >= HEADER && footer_at <= len - TRAILER {
                let footer = backing
                    .read_at(footer_at, (len - TRAILER - footer_at) as usize)
                    .map_err(e)?;
                let (meta, chunk_ends) = parse_footer(&footer)?;
                return Ok(Opened {
                    kind: super::Kind::Torch,
                    meta,
                    chunk_ends: Some(chunk_ends),
                    frames: (HEADER, footer_at - HEADER),
                    backing,
                });
            }
        }
    }
    let mut meta = Meta::default();
    meta.duration_ms = last_block_end(&backing, len).map_err(e)?;
    Ok(Opened {
        kind: super::Kind::Torch,
        meta,
        chunk_ends: None,
        frames: (HEADER, len - HEADER),
        backing,
    })
}

pub(crate) fn peek_meta(backing: &Backing) -> Result<Option<Meta>, String> {
    let e = |e: io::Error| e.to_string();
    let len = backing.len().map_err(e)?;
    if len < HEADER + TRAILER {
        return Ok(None);
    }
    let trailer = backing
        .read_at(len - TRAILER, TRAILER as usize)
        .map_err(e)?;
    if &trailer[8..12] != END_MAGIC {
        return Ok(None);
    }
    let footer_at = u64::from_le_bytes(trailer[0..8].try_into().unwrap());
    if footer_at < HEADER || footer_at + 4 > len - TRAILER {
        return Ok(None);
    }
    let meta_len = u32_at(&backing.read_at(footer_at, 4).map_err(e)?, 0) as u64;
    if footer_at + 4 + meta_len > len - TRAILER {
        return Ok(None);
    }
    let text = backing
        .read_at(footer_at + 4, meta_len as usize)
        .map_err(e)?;
    Meta::from_json(&String::from_utf8_lossy(&text)).map(Some)
}

fn parse_footer(footer: &[u8]) -> Result<(Meta, Vec<u32>), String> {
    let bad = || "a damaged footer".to_owned();
    let meta_len = footer.get(0..4).map(|b| u32_at(b, 0)).ok_or_else(bad)? as usize;
    let meta_text = footer.get(4..4 + meta_len).ok_or_else(bad)?;
    let meta = Meta::from_json(&String::from_utf8_lossy(meta_text))?;
    let at = 4 + meta_len;
    let count = footer
        .get(at..at + 4)
        .map(|b| u32_at(b, 0))
        .ok_or_else(bad)? as usize;
    let ends = footer.get(at + 4..at + 4 + count * 4).ok_or_else(bad)?;
    Ok((
        meta,
        ends.chunks_exact(4)
            .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
            .collect(),
    ))
}

fn last_block_end(backing: &Backing, len: u64) -> io::Result<u32> {
    let mut r = backing.range(HEADER, len - HEADER)?;
    let mut end = 0;
    loop {
        match read_head(&mut r) {
            Ok(Some(head)) => {
                let skipped = io::copy(
                    &mut (&mut r).take(u64::from(head.packed_len)),
                    &mut io::sink(),
                )?;
                if skipped < u64::from(head.packed_len) {
                    return Ok(end);
                }
                end = head.end_ms;
            }
            Ok(None) => return Ok(end),
            Err(e) if super::truncated(&e) => return Ok(end),
            Err(e) => return Err(e),
        }
    }
}

pub(crate) struct Encoder {
    out: Out,
    written: u64,
    packed: Vec<u8>,
}

impl Encoder {
    pub(crate) fn new(path: Option<&std::path::Path>) -> Result<Encoder, String> {
        let mut out = Out::create(path)?;
        out.write_all(MAGIC)
            .and_then(|()| out.write_all(&[VERSION]))
            .map_err(|e| e.to_string())?;
        Ok(Encoder {
            out,
            written: HEADER,
            packed: Vec::new(),
        })
    }
}

impl super::Encoder for Encoder {
    fn block(&mut self, raw: &[u8], start_ms: u32, end_ms: u32) -> Result<(), String> {
        if raw.is_empty() {
            return Ok(());
        }
        self.packed.clear();
        let mut deflate =
            flate2::write::DeflateEncoder::new(std::mem::take(&mut self.packed), super::level());
        deflate.write_all(raw).map_err(|e| e.to_string())?;
        self.packed = deflate.finish().map_err(|e| e.to_string())?;
        let mut head = [0u8; 16];
        head[0..4].copy_from_slice(&(raw.len() as u32).to_le_bytes());
        head[4..8].copy_from_slice(&(self.packed.len() as u32).to_le_bytes());
        head[8..12].copy_from_slice(&start_ms.to_le_bytes());
        head[12..16].copy_from_slice(&end_ms.to_le_bytes());
        self.out
            .write_all(&head)
            .and_then(|()| self.out.write_all(&self.packed))
            .and_then(|()| self.out.flush())
            .map_err(|e| e.to_string())?;
        self.written += 16 + self.packed.len() as u64;
        Ok(())
    }

    fn finish(self: Box<Self>, meta: &Meta, chunk_ends: &[u32]) -> Result<super::Finished, String> {
        let mut this = *self;
        let meta_json = meta.to_json("TORCH");
        let footer_at = this.written + 4;
        let mut tail = Vec::with_capacity(
            4 + 4 + meta_json.len() + 4 + chunk_ends.len() * 4 + TRAILER as usize,
        );
        tail.extend_from_slice(&0u32.to_le_bytes());
        tail.extend_from_slice(&(meta_json.len() as u32).to_le_bytes());
        tail.extend_from_slice(meta_json.as_bytes());
        tail.extend_from_slice(&(chunk_ends.len() as u32).to_le_bytes());
        for end in chunk_ends {
            tail.extend_from_slice(&end.to_le_bytes());
        }
        tail.extend_from_slice(&footer_at.to_le_bytes());
        tail.extend_from_slice(END_MAGIC);
        this.out
            .write_all(&tail)
            .and_then(|()| this.out.flush())
            .map_err(|e| e.to_string())?;
        let size = this.written + tail.len() as u64;
        match this.out {
            #[cfg(not(target_arch = "wasm32"))]
            Out::File(file) => {
                let file = file.into_inner().map_err(|e| e.to_string())?;
                file.sync_all().map_err(|e| e.to_string())?;
                Ok(super::Finished { size, bytes: None })
            }
            Out::Memory(bytes) => Ok(super::Finished {
                size,
                bytes: Some(bytes),
            }),
        }
    }
}
