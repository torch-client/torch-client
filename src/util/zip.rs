use std::io::Read;
#[cfg(any(test, feature = "replay", all(singleplayer, target_os = "android")))]
use std::io::{Seek, SeekFrom};

const EOCD_SIG: u32 = 0x0605_4b50;
const CENTRAL_SIG: u32 = 0x0201_4b50;
const LOCAL_SIG: u32 = 0x0403_4b50;

const CENTRAL_FIXED: usize = 46;
const LOCAL_FIXED: usize = 30;

const MAX_COMMENT: u64 = 0xFFFF;

pub struct Entry {
    pub name: String,
    offset: u64,
    compressed: u64,
    uncompressed: u64,
    method: u16,
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

const EOCD_FIXED: usize = 22;

fn at(jar: &[u8], from: usize, len: usize) -> Result<&[u8], String> {
    from.checked_add(len)
        .and_then(|end| jar.get(from..end))
        .ok_or_else(|| "the archive ends mid-record".to_owned())
}

struct End {
    count: u16,
    cd_size: u32,
    cd_offset: u32,
}

fn find_end(tail: &[u8]) -> Result<End, String> {
    if tail.len() < EOCD_FIXED {
        return Err("the file is too short to be a zip archive".into());
    }
    let eocd = (0..=tail.len() - EOCD_FIXED)
        .rev()
        .find(|&i| u32_at(tail, i) == EOCD_SIG)
        .ok_or("no end of central directory record")?;
    let rec = &tail[eocd..];
    let end = End {
        count: u16_at(rec, 10),
        cd_size: u32_at(rec, 12),
        cd_offset: u32_at(rec, 16),
    };
    if end.count == 0xFFFF || end.cd_size == 0xFFFF_FFFF || end.cd_offset == 0xFFFF_FFFF {
        return Err("zip64 archives are not supported".into());
    }
    Ok(end)
}

fn tail_len(len: u64) -> usize {
    (MAX_COMMENT + EOCD_FIXED as u64).min(len) as usize
}

fn parse_central(cd: &[u8], count: u16) -> Result<Vec<Entry>, String> {
    let mut out = Vec::with_capacity(count as usize);
    let mut pos = 0usize;
    for _ in 0..count {
        if pos + CENTRAL_FIXED > cd.len() || u32_at(cd, pos) != CENTRAL_SIG {
            return Err("the central directory is malformed".into());
        }
        let name_len = u16_at(cd, pos + 28) as usize;
        let extra_len = u16_at(cd, pos + 30) as usize;
        let comment_len = u16_at(cd, pos + 32) as usize;
        let name_at = pos + CENTRAL_FIXED;
        let name = String::from_utf8_lossy(at(cd, name_at, name_len)?).into_owned();
        out.push(Entry {
            name,
            offset: u32_at(cd, pos + 42) as u64,
            compressed: u32_at(cd, pos + 20) as u64,
            uncompressed: u32_at(cd, pos + 24) as u64,
            method: u16_at(cd, pos + 10),
        });
        pos = name_at + name_len + extra_len + comment_len;
    }
    Ok(out)
}

pub fn entries(jar: &[u8]) -> Result<Vec<Entry>, String> {
    let end = find_end(&jar[jar.len() - tail_len(jar.len() as u64)..])?;
    parse_central(
        at(jar, end.cd_offset as usize, end.cd_size as usize)?,
        end.count,
    )
}

fn local_skip(head: &[u8]) -> Result<usize, String> {
    if u32_at(head, 0) != LOCAL_SIG {
        return Err("an entry has no local header".into());
    }
    Ok(u16_at(head, 26) as usize + u16_at(head, 28) as usize)
}

fn inflate(raw: &[u8], entry: &Entry) -> Result<Vec<u8>, String> {
    match entry.method {
        0 => Ok(raw.to_vec()),
        8 => {
            let mut out = Vec::with_capacity(entry.uncompressed as usize);
            flate2::read::DeflateDecoder::new(raw)
                .take(entry.uncompressed + 1)
                .read_to_end(&mut out)
                .map_err(|e| e.to_string())?;
            if out.len() as u64 > entry.uncompressed {
                return Err(format!(
                    "{} inflates past the {} bytes its directory entry declares",
                    entry.name, entry.uncompressed
                ));
            }
            Ok(out)
        }
        m => Err(format!("compression method {m} is not supported")),
    }
}

pub fn read(jar: &[u8], entry: &Entry) -> Result<Vec<u8>, String> {
    let head_at = entry.offset as usize;
    let skip = local_skip(at(jar, head_at, LOCAL_FIXED)?)?;
    inflate(
        at(jar, head_at + LOCAL_FIXED + skip, entry.compressed as usize)?,
        entry,
    )
}

impl Entry {
    #[cfg(feature = "replay")]
    pub fn stored_len(&self) -> u64 {
        self.compressed
    }

    #[cfg(feature = "replay")]
    pub fn deflated(&self) -> Result<bool, String> {
        match self.method {
            0 => Ok(false),
            8 => Ok(true),
            m => Err(format!("compression method {m} is not supported")),
        }
    }
}

#[cfg(feature = "replay")]
pub fn data_start(jar: &[u8], entry: &Entry) -> Result<usize, String> {
    let head_at = entry.offset as usize;
    let skip = local_skip(at(jar, head_at, LOCAL_FIXED)?)?;
    let start = head_at + LOCAL_FIXED + skip;
    at(jar, start, entry.compressed as usize)?;
    Ok(start)
}

#[cfg(feature = "replay")]
pub fn data_start_in(file: &mut (impl Read + Seek), entry: &Entry) -> Result<u64, String> {
    let mut head = [0u8; LOCAL_FIXED];
    let len = file.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
    file.seek(SeekFrom::Start(entry.offset))
        .and_then(|_| file.read_exact(&mut head))
        .map_err(|e| e.to_string())?;
    let start = entry.offset + (LOCAL_FIXED + local_skip(&head)?) as u64;
    if start + entry.compressed > len {
        return Err("the archive ends mid-record".into());
    }
    Ok(start)
}

#[cfg(any(test, feature = "replay", all(singleplayer, target_os = "android")))]
pub fn entries_in(file: &mut (impl Read + Seek)) -> Result<Vec<Entry>, String> {
    let len = file.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
    let mut tail = vec![0u8; tail_len(len)];
    file.seek(SeekFrom::Start(len - tail.len() as u64))
        .and_then(|_| file.read_exact(&mut tail))
        .map_err(|e| e.to_string())?;
    let end = find_end(&tail)?;
    if u64::from(end.cd_offset) + u64::from(end.cd_size) > len {
        return Err("the archive ends mid-record".into());
    }
    let mut cd = vec![0u8; end.cd_size as usize];
    file.seek(SeekFrom::Start(end.cd_offset.into()))
        .and_then(|_| file.read_exact(&mut cd))
        .map_err(|e| e.to_string())?;
    parse_central(&cd, end.count)
}

#[cfg(any(test, feature = "replay", all(singleplayer, target_os = "android")))]
pub fn read_in(file: &mut (impl Read + Seek), entry: &Entry) -> Result<Vec<u8>, String> {
    let mut head = [0u8; LOCAL_FIXED];
    file.seek(SeekFrom::Start(entry.offset))
        .and_then(|_| file.read_exact(&mut head))
        .map_err(|e| e.to_string())?;
    let skip = local_skip(&head)?;
    file.seek(SeekFrom::Current(skip as i64))
        .map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    file.take(entry.compressed)
        .read_to_end(&mut raw)
        .map_err(|e| e.to_string())?;
    if raw.len() as u64 != entry.compressed {
        return Err("the archive ends mid-record".into());
    }
    inflate(&raw, entry)
}

#[cfg(any(
    test,
    singleplayer,
    feature = "replay",
    all(target_arch = "wasm32", feature = "asset_download")
))]
pub struct Writer<W: std::io::Write> {
    out: W,
    central: Vec<u8>,
    count: u16,
    written: u64,
}

#[cfg(any(
    test,
    singleplayer,
    feature = "replay",
    all(target_arch = "wasm32", feature = "asset_download")
))]
impl<W: std::io::Write> Writer<W> {
    const VERSION: u16 = 20;
    const FLAG_UTF8: u16 = 1 << 11;
    const DEFLATE: u16 = 8;
    const DOS_DATE: u16 = (1 << 5) | 1;
    const MAX_32: u64 = 0xFFFF_FFFE;

    pub fn new(out: W) -> Self {
        Writer {
            out,
            central: Vec::new(),
            count: 0,
            written: 0,
        }
    }

    pub fn add(&mut self, name: &str, data: &[u8]) -> Result<(), String> {
        use std::io::Write;

        let too_large = || "too large for a zip archive (over 4 GiB or 65,534 files)".to_owned();
        if self.count == 0xFFFE || data.len() as u64 > Self::MAX_32 || self.written > Self::MAX_32 {
            return Err(too_large());
        }
        let name_len =
            u16::try_from(name.len()).map_err(|_| format!("the path {name} is too long"))?;

        let mut enc =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(data).expect("deflate into a Vec");
        let packed = enc.finish().expect("deflate into a Vec");
        if packed.len() as u64 > Self::MAX_32 {
            return Err(too_large());
        }
        let mut crc = flate2::Crc::new();
        crc.update(data);

        let common = Self::common(crc.sum(), packed.len() as u32, data.len() as u32, name_len);

        let mut head = Vec::with_capacity(4 + common.len() + name.len());
        head.extend_from_slice(&LOCAL_SIG.to_le_bytes());
        head.extend_from_slice(&common);
        head.extend_from_slice(name.as_bytes());
        self.out
            .write_all(&head)
            .and_then(|()| self.out.write_all(&packed))
            .map_err(|e| e.to_string())?;

        self.push_central(&common, name);

        self.written += (head.len() + packed.len()) as u64;
        self.count += 1;
        Ok(())
    }

    #[cfg(feature = "replay")]
    pub fn add_packed(
        &mut self,
        name: &str,
        packed: &mut impl Read,
        packed_len: u64,
        raw_len: u64,
        crc: u32,
    ) -> Result<(), String> {
        let too_large = || "too large for a zip archive (over 4 GiB or 65,534 files)".to_owned();
        if self.count == 0xFFFE
            || raw_len > Self::MAX_32
            || packed_len > Self::MAX_32
            || self.written > Self::MAX_32
        {
            return Err(too_large());
        }
        let name_len =
            u16::try_from(name.len()).map_err(|_| format!("the path {name} is too long"))?;
        let common = Self::common(crc, packed_len as u32, raw_len as u32, name_len);
        let mut head = Vec::with_capacity(4 + common.len() + name.len());
        head.extend_from_slice(&LOCAL_SIG.to_le_bytes());
        head.extend_from_slice(&common);
        head.extend_from_slice(name.as_bytes());
        self.out.write_all(&head).map_err(|e| e.to_string())?;
        let copied = std::io::copy(&mut packed.take(packed_len), &mut self.out)
            .map_err(|e| e.to_string())?;
        if copied != packed_len {
            return Err(format!(
                "{name}: the packed stream ended after {copied} of {packed_len} bytes"
            ));
        }
        self.push_central(&common, name);
        self.written += head.len() as u64 + packed_len;
        self.count += 1;
        Ok(())
    }

    fn common(crc: u32, packed_len: u32, raw_len: u32, name_len: u16) -> Vec<u8> {
        let mut common = Vec::with_capacity(26);
        common.extend_from_slice(&Self::VERSION.to_le_bytes());
        common.extend_from_slice(&Self::FLAG_UTF8.to_le_bytes());
        common.extend_from_slice(&Self::DEFLATE.to_le_bytes());
        common.extend_from_slice(&0u16.to_le_bytes());
        common.extend_from_slice(&Self::DOS_DATE.to_le_bytes());
        common.extend_from_slice(&crc.to_le_bytes());
        common.extend_from_slice(&packed_len.to_le_bytes());
        common.extend_from_slice(&raw_len.to_le_bytes());
        common.extend_from_slice(&name_len.to_le_bytes());
        common.extend_from_slice(&0u16.to_le_bytes());
        common
    }

    fn push_central(&mut self, common: &[u8], name: &str) {
        self.central.extend_from_slice(&CENTRAL_SIG.to_le_bytes());
        self.central.extend_from_slice(&Self::VERSION.to_le_bytes());
        self.central.extend_from_slice(common);
        self.central.extend_from_slice(&[0u8; 2 + 2 + 2 + 4]);
        self.central
            .extend_from_slice(&(self.written as u32).to_le_bytes());
        self.central.extend_from_slice(name.as_bytes());
    }

    pub fn finish(mut self) -> Result<(W, u64), String> {
        if self.written > Self::MAX_32 || self.central.len() as u64 > Self::MAX_32 {
            return Err("too large for a zip archive (over 4 GiB)".into());
        }
        let mut end = Vec::with_capacity(EOCD_FIXED);
        end.extend_from_slice(&EOCD_SIG.to_le_bytes());
        end.extend_from_slice(&[0u8; 4]);
        end.extend_from_slice(&self.count.to_le_bytes());
        end.extend_from_slice(&self.count.to_le_bytes());
        end.extend_from_slice(&(self.central.len() as u32).to_le_bytes());
        end.extend_from_slice(&(self.written as u32).to_le_bytes());
        end.extend_from_slice(&0u16.to_le_bytes());
        self.out
            .write_all(&self.central)
            .and_then(|()| self.out.write_all(&end))
            .and_then(|()| self.out.flush())
            .map_err(|e| e.to_string())?;
        let len = self.written + (self.central.len() + end.len()) as u64;
        Ok((self.out, len))
    }
}

#[cfg(any(test, all(target_arch = "wasm32", feature = "asset_download")))]
pub fn write(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = Writer::new(Vec::new());
    for (name, data) in files {
        zip.add(name, data)
            .expect("an in-memory archive within the zip limits");
    }
    zip.finish()
        .expect("an in-memory archive within the zip limits")
        .0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_written_archive_reads_back() {
        let files: [(&str, &[u8]); 2] = [("options.json", b"{\"fov\":70}"), ("mods/a b.txt", b"")];
        let zip = write(&files);
        let found = entries(&zip).unwrap();
        assert_eq!(found.len(), 2);
        for ((name, data), entry) in files.iter().zip(&found) {
            assert_eq!(&entry.name, name);
            assert_eq!(read(&zip, entry).unwrap(), *data);
        }
    }

    #[test]
    fn a_streamed_archive_reads_back_from_a_file() {
        let files: [(&str, &[u8]); 3] = [
            ("w/world.json", b"{}"),
            ("w/region/r.0.0", &[7u8; 5000]),
            ("w/empty", b""),
        ];
        let mut zip = Writer::new(Vec::new());
        for (name, data) in files {
            zip.add(name, data).unwrap();
        }
        let (bytes, len) = zip.finish().unwrap();
        assert_eq!(len, bytes.len() as u64);
        let mut file = std::io::Cursor::new(&bytes);
        let found = entries_in(&mut file).unwrap();
        assert_eq!(found.len(), 3);
        for ((name, data), entry) in files.iter().zip(&found) {
            assert_eq!(&entry.name, name);
            assert_eq!(read_in(&mut file, entry).unwrap(), *data);
            assert_eq!(read(&bytes, entry).unwrap(), *data);
        }
    }

    #[test]
    fn a_file_too_short_to_be_an_archive_is_an_error() {
        for bytes in [
            &[][..],
            &[0x50, 0x4b][..],
            &[0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0][..],
        ] {
            assert!(entries(bytes).is_err(), "{bytes:?}");
        }
    }

    #[test]
    fn an_empty_archive_has_no_entries() {
        let mut bytes = vec![0u8; EOCD_FIXED];
        bytes[..4].copy_from_slice(&EOCD_SIG.to_le_bytes());
        assert_eq!(entries(&bytes).map(|e| e.len()), Ok(0));
    }

    #[test]
    fn a_slice_past_the_end_or_overflowing_is_an_error() {
        assert!(at(&[1, 2, 3], 2, 2).is_err());
        assert!(at(&[1, 2, 3], usize::MAX, 2).is_err());
        assert_eq!(at(&[1, 2, 3], 1, 2), Ok(&[2, 3][..]));
    }
}
