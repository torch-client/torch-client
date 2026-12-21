use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};

use mlua::{Error, Lua, MetaMethod, Table, UserData, UserDataMethods, Value};
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};

use super::api::Ctx;
use super::game::{self, Pending, game_fn};

const MAX_FILE: u64 = 64 << 20;
const MAX_INFLATED: u64 = 512 << 20;
const MAX_READS: usize = 4;
const MAX_UNPACK: usize = 1 << 24;
#[cfg(not(target_arch = "wasm32"))]
const MAX_VARINTS: usize = 1 << 26;
#[cfg(target_arch = "wasm32")]
const MAX_VARINTS: usize = MAX_UNPACK;
const NO_CELL: u16 = u16::MAX;

static READING: AtomicUsize = AtomicUsize::new(0);
static GENERATION: AtomicU64 = AtomicU64::new(0);

pub(super) fn forget() {
    GENERATION.fetch_add(1, Relaxed);
}

pub(super) fn generation() -> u64 {
    GENERATION.load(Relaxed)
}

pub(super) enum JobResult {
    Tag(NbtTag),
    File(Mutex<Option<Result<NbtCompound, String>>>),
    Saved(Result<u64, String>),
    Read(Result<(), String>),
    Captured(Result<bool, String>),
    Loaded(Mutex<Option<Result<super::image::Loaded, String>>>),
    Picture(Mutex<Option<Result<super::image::DecodedPicture, String>>>),
    Http(super::web::Answer),
}

impl JobResult {
    pub fn fill(&self, lua: &Lua, e: &Table) -> mlua::Result<()> {
        let failed = |why: &str| -> mlua::Result<()> {
            e.raw_set("ok", false)?;
            e.raw_set("error", why)
        };
        match self {
            JobResult::Tag(tag) => {
                e.raw_set("result", to_lua(lua, tag)?)?;
                e.raw_set("ok", true)
            }
            JobResult::File(slot) => {
                match slot.lock().unwrap_or_else(PoisonError::into_inner).take() {
                    Some(Ok(root)) => match owned_compound(lua, root) {
                        Ok(t) => {
                            e.raw_set("result", t)?;
                            e.raw_set("ok", true)
                        }
                        Err(err) => failed(&format!("could not convert the document: {err}")),
                    },
                    Some(Err(why)) => failed(&why),
                    None => failed("already delivered"),
                }
            }
            JobResult::Saved(Ok(size)) => {
                e.raw_set("size", *size)?;
                e.raw_set("ok", true)
            }
            JobResult::Http(Ok((status, body))) => match lua.create_string(body) {
                Ok(body) => {
                    e.raw_set("status", *status)?;
                    e.raw_set("body", body)?;
                    e.raw_set("ok", true)
                }
                Err(err) => failed(&format!("no room for the response: {err}")),
            },
            JobResult::Saved(Err(why))
            | JobResult::Read(Err(why))
            | JobResult::Captured(Err(why))
            | JobResult::Http(Err(why)) => failed(why),
            JobResult::Read(Ok(())) => e.raw_set("ok", true),
            JobResult::Captured(Ok(partial)) => {
                e.raw_set("partial", *partial)?;
                e.raw_set("ok", true)
            }
            JobResult::Loaded(slot) => {
                match slot.lock().unwrap_or_else(PoisonError::into_inner).take() {
                    Some(Ok(loaded)) => match super::image::adopt(lua, loaded)? {
                        Ok(image) => {
                            e.raw_set("image", image)?;
                            e.raw_set("ok", true)
                        }
                        Err(why) => failed(&why),
                    },
                    Some(Err(why)) => failed(&why),
                    None => failed("already delivered"),
                }
            }
            JobResult::Picture(slot) => {
                match slot.lock().unwrap_or_else(PoisonError::into_inner).take() {
                    Some(Ok(decoded)) => match super::image::show_picture(lua, decoded)? {
                        Ok(image) => {
                            e.raw_set("image", image)?;
                            e.raw_set("ok", true)
                        }
                        Err(why) => failed(&why),
                    },
                    Some(Err(why)) => failed(&why),
                    None => failed("already delivered"),
                }
            }
        }
    }
}

pub(super) fn compound_to_lua(lua: &Lua, c: &NbtCompound) -> mlua::Result<Table> {
    let t = lua.create_table_with_capacity(0, c.len())?;
    for (k, v) in c.iter() {
        t.raw_set(k.to_str().as_ref(), to_lua(lua, v)?)?;
    }
    Ok(t)
}

fn to_lua(lua: &Lua, tag: &NbtTag) -> mlua::Result<Value> {
    Ok(match tag {
        NbtTag::Byte(v) => Value::Number(*v as f64),
        NbtTag::Short(v) => Value::Number(*v as f64),
        NbtTag::Int(v) => Value::Number(*v as f64),
        NbtTag::Long(v) => Value::Number(*v as f64),
        NbtTag::Float(v) => Value::Number(*v as f64),
        NbtTag::Double(v) => Value::Number(*v),
        NbtTag::String(s) => Value::String(lua.create_string(s.to_str().as_ref())?),
        NbtTag::ByteArray(v) => numbers(lua, v.iter().map(|&b| b as i8 as f64))?,
        NbtTag::IntArray(v) => numbers(lua, v.iter().map(|&n| n as f64))?,
        NbtTag::LongArray(v) => numbers(lua, v.iter().map(|&n| n as f64))?,
        NbtTag::List(l) => list(lua, l)?,
        NbtTag::Compound(c) => Value::Table(compound_to_lua(lua, c)?),
    })
}

fn owned_compound(lua: &Lua, c: NbtCompound) -> mlua::Result<Table> {
    let t = lua.create_table_with_capacity(0, c.len())?;
    for (k, v) in c {
        t.raw_set(k.to_str().as_ref(), owned(lua, v)?)?;
    }
    Ok(t)
}

fn owned(lua: &Lua, tag: NbtTag) -> mlua::Result<Value> {
    match tag {
        NbtTag::ByteArray(v) => array(lua, Data::Byte(v.into_iter().map(|b| b as i8).collect())),
        NbtTag::IntArray(v) => array(lua, Data::Int(v)),
        NbtTag::LongArray(v) => array(lua, Data::Long(v)),
        NbtTag::Compound(c) => Ok(Value::Table(owned_compound(lua, c)?)),
        NbtTag::List(l) => owned_list(lua, l),
        other => to_lua(lua, &other),
    }
}

fn owned_list(lua: &Lua, l: NbtList) -> mlua::Result<Value> {
    fn each<T>(lua: &Lua, v: Vec<T>, f: impl Fn(T) -> mlua::Result<Value>) -> mlua::Result<Value> {
        let t = lua.create_table_with_capacity(v.len(), 0)?;
        for (i, x) in v.into_iter().enumerate() {
            t.raw_set(i + 1, f(x)?)?;
        }
        Ok(Value::Table(t))
    }
    match l {
        NbtList::ByteArray(v) => each(lua, v, |a| owned(lua, NbtTag::ByteArray(a))),
        NbtList::IntArray(v) => each(lua, v, |a| owned(lua, NbtTag::IntArray(a))),
        NbtList::LongArray(v) => each(lua, v, |a| owned(lua, NbtTag::LongArray(a))),
        NbtList::Compound(v) => each(lua, v, |c| Ok(Value::Table(owned_compound(lua, c)?))),
        NbtList::List(v) => each(lua, v, |l| owned_list(lua, l)),
        other => list(lua, &other),
    }
}

fn numbers(lua: &Lua, it: impl ExactSizeIterator<Item = f64>) -> mlua::Result<Value> {
    let t = lua.create_table_with_capacity(it.len(), 0)?;
    for (i, n) in it.enumerate() {
        t.raw_set(i + 1, n)?;
    }
    Ok(Value::Table(t))
}

fn list(lua: &Lua, l: &NbtList) -> mlua::Result<Value> {
    fn each<T>(lua: &Lua, v: &[T], f: impl Fn(&T) -> mlua::Result<Value>) -> mlua::Result<Value> {
        let t = lua.create_table_with_capacity(v.len(), 0)?;
        for (i, x) in v.iter().enumerate() {
            t.raw_set(i + 1, f(x)?)?;
        }
        Ok(Value::Table(t))
    }
    match l {
        NbtList::Empty => Ok(Value::Table(lua.create_table()?)),
        NbtList::Byte(v) => numbers(lua, v.iter().map(|&n| n as f64)),
        NbtList::Short(v) => numbers(lua, v.iter().map(|&n| n as f64)),
        NbtList::Int(v) => numbers(lua, v.iter().map(|&n| n as f64)),
        NbtList::Long(v) => numbers(lua, v.iter().map(|&n| n as f64)),
        NbtList::Float(v) => numbers(lua, v.iter().map(|&n| n as f64)),
        NbtList::Double(v) => numbers(lua, v.iter().copied()),
        NbtList::ByteArray(v) => each(lua, v, |a| numbers(lua, a.iter().map(|&b| b as i8 as f64))),
        NbtList::String(v) => each(lua, v, |s| {
            Ok(Value::String(lua.create_string(s.to_str().as_ref())?))
        }),
        NbtList::List(v) => each(lua, v, |l| list(lua, l)),
        NbtList::Compound(v) => each(lua, v, |c| Ok(Value::Table(compound_to_lua(lua, c)?))),
        NbtList::IntArray(v) => each(lua, v, |a| numbers(lua, a.iter().map(|&n| n as f64))),
        NbtList::LongArray(v) => each(lua, v, |a| numbers(lua, a.iter().map(|&n| n as f64))),
    }
}

const MAX_WRITE_DEPTH: usize = 64;
const EXACT: f64 = 9_007_199_254_740_992.0;

pub(super) fn lua_to_compound(t: &Table, path: &str) -> Result<NbtCompound, String> {
    compound_of(t, path, 0)
}

fn compound_of(t: &Table, path: &str, depth: usize) -> Result<NbtCompound, String> {
    if depth > MAX_WRITE_DEPTH {
        return Err(format!("{path} is nested more than {MAX_WRITE_DEPTH} deep"));
    }
    let mut values = Vec::new();
    for pair in t.pairs::<Value, Value>() {
        let (k, v) = pair.map_err(|e| e.to_string())?;
        let Value::String(k) = k else {
            return Err(format!(
                "{path} mixes string keys with others; a compound's keys are strings"
            ));
        };
        let k = k
            .to_str()
            .map_err(|_| format!("{path} has a key that is not UTF-8"))?
            .to_string();
        let tag = tag_of(&v, &format!("{path}.{k}"), depth + 1)?;
        values.push((k, tag));
    }
    values.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(NbtCompound::from_values(
        values.into_iter().map(|(k, v)| (k.into(), v)).collect(),
    ))
}

fn whole_tag(n: f64) -> Option<NbtTag> {
    if n.fract() != 0.0 || n.abs() >= EXACT {
        return None;
    }
    Some(if n >= f64::from(i32::MIN) && n <= f64::from(i32::MAX) {
        NbtTag::Int(n as i32)
    } else {
        NbtTag::Long(n as i64)
    })
}

fn tag_of(v: &Value, path: &str, depth: usize) -> Result<NbtTag, String> {
    Ok(match v {
        Value::Boolean(b) => NbtTag::Byte(*b as i8),
        Value::Integer(i) => whole_tag(*i as f64).unwrap_or(NbtTag::Long(*i as i64)),
        Value::Number(n) if !n.is_finite() => return Err(format!("{path} is NaN or infinite")),
        Value::Number(n) => whole_tag(*n).unwrap_or(NbtTag::Double(*n)),
        Value::String(s) => NbtTag::String(
            s.to_str()
                .map_err(|_| format!("{path} is not UTF-8"))?
                .to_string()
                .into(),
        ),
        Value::UserData(ud) => {
            let a = ud
                .borrow::<Array>()
                .map_err(|_| format!("{path} is a userdata that is not an array handle"))?;
            match a.0.as_ref() {
                Data::Byte(v) => NbtTag::ByteArray(v.iter().map(|&b| b as u8).collect()),
                Data::Int(v) => NbtTag::IntArray(v.clone()),
                Data::Long(v) => NbtTag::LongArray(v.clone()),
                Data::Unpacked(v) => NbtTag::IntArray(v.iter().map(|&n| n as i32).collect()),
            }
        }
        Value::Table(t) => {
            if depth > MAX_WRITE_DEPTH {
                return Err(format!("{path} is nested more than {MAX_WRITE_DEPTH} deep"));
            }
            let n = t.raw_len();
            if n == 0 {
                return Ok(NbtTag::Compound(compound_of(t, path, depth)?));
            }
            let mut items = Vec::with_capacity(n);
            for i in 1..=n {
                items.push(tag_of(
                    &t.raw_get::<Value>(i).map_err(|e| e.to_string())?,
                    &format!("{path}[{i}]"),
                    depth + 1,
                )?);
            }
            if t.pairs::<Value, Value>().count() != n {
                return Err(format!("{path} mixes 1..n keys with others"));
            }
            NbtTag::List(list_of(items, path)?)
        }
        other => {
            return Err(format!(
                "{path} is a {}, which NBT cannot hold",
                other.type_name()
            ));
        }
    })
}

fn list_of(items: Vec<NbtTag>, path: &str) -> Result<NbtList, String> {
    let numeric = items
        .iter()
        .all(|t| matches!(t, NbtTag::Int(_) | NbtTag::Long(_) | NbtTag::Double(_)));
    if numeric {
        let f = |t: &NbtTag| match t {
            NbtTag::Int(n) => *n as f64,
            NbtTag::Long(n) => *n as f64,
            NbtTag::Double(n) => *n,
            _ => 0.0,
        };
        if items.iter().any(|t| matches!(t, NbtTag::Double(_))) {
            return Ok(NbtList::Double(items.iter().map(f).collect()));
        }
        if items.iter().any(|t| matches!(t, NbtTag::Long(_))) {
            return Ok(NbtList::Long(items.iter().map(|t| f(t) as i64).collect()));
        }
        return Ok(NbtList::Int(items.iter().map(|t| f(t) as i32).collect()));
    }
    let first = std::mem::discriminant(&items[0]);
    if items.iter().any(|t| std::mem::discriminant(t) != first) {
        return Err(format!("{path} mixes tag types; an NBT list holds one"));
    }
    let mut it = items.into_iter();
    let Some(head) = it.next() else {
        return Ok(NbtList::Empty);
    };
    macro_rules! all {
        ($v:ident, $head:ident) => {
            NbtList::$v(
                std::iter::once($head)
                    .chain(it.filter_map(|t| if let NbtTag::$v(x) = t { Some(x) } else { None }))
                    .collect(),
            )
        };
    }
    Ok(match head {
        NbtTag::Byte(x) => all!(Byte, x),
        NbtTag::String(x) => all!(String, x),
        NbtTag::Compound(x) => all!(Compound, x),
        NbtTag::List(x) => all!(List, x),
        NbtTag::ByteArray(x) => all!(ByteArray, x),
        NbtTag::IntArray(x) => all!(IntArray, x),
        NbtTag::LongArray(x) => all!(LongArray, x),
        _ => return Err(format!("{path} holds a tag type no list is written for")),
    })
}

#[derive(Clone)]
enum Data {
    Byte(Vec<i8>),
    Int(Vec<i32>),
    Long(Vec<i64>),
    Unpacked(Vec<u32>),
}

impl Data {
    fn len(&self) -> usize {
        match self {
            Data::Byte(v) => v.len(),
            Data::Int(v) => v.len(),
            Data::Long(v) => v.len(),
            Data::Unpacked(v) => v.len(),
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Data::Byte(_) => "byte",
            Data::Int(_) => "int",
            Data::Long(_) => "long",
            Data::Unpacked(_) => "unpacked",
        }
    }

    fn get(&self, i: usize) -> Option<f64> {
        match self {
            Data::Byte(v) => v.get(i).map(|&n| n as f64),
            Data::Int(v) => v.get(i).map(|&n| n as f64),
            Data::Long(v) => v.get(i).map(|&n| n as f64),
            Data::Unpacked(v) => v.get(i).map(|&n| n as f64),
        }
    }

    fn each_index(&self, what: &str, mut f: impl FnMut(usize, u32)) -> Result<(), String> {
        match self {
            Data::Byte(v) => v
                .iter()
                .enumerate()
                .for_each(|(i, &n)| f(i, n as u8 as u32)),
            Data::Int(v) => v.iter().enumerate().for_each(|(i, &n)| f(i, n as u32)),
            Data::Unpacked(v) => v.iter().enumerate().for_each(|(i, &n)| f(i, n)),
            Data::Long(_) => {
                return Err(format!(
                    "{what} works on a byte, int or unpacked array, not a long array"
                ));
            }
        }
        Ok(())
    }
}

struct Array(Arc<Data>);

fn mcedit_ids(blocks: &[i8], data: &[i8], add: &[i8]) -> Vec<u32> {
    blocks
        .iter()
        .enumerate()
        .map(|(i, &b)| {
            let high = add.get(i >> 1).map_or(0, |&a| {
                if i & 1 == 0 {
                    a as u8 & 0x0f
                } else {
                    a as u8 >> 4
                }
            });
            let meta = data.get(i).map_or(0, |&d| d as u8 & 0x0f);
            (u32::from(high) << 12) | (u32::from(b as u8) << 4) | u32::from(meta)
        })
        .collect()
}

fn bytes_of<'a>(d: &'a Data, what: &str) -> mlua::Result<&'a [i8]> {
    match d {
        Data::Byte(v) => Ok(v),
        other => Err(Error::runtime(format!(
            "array:mcedit: {what} is a byte array, not a {} array",
            other.kind()
        ))),
    }
}

#[derive(Clone)]
pub(super) struct Indices {
    data: Arc<Data>,
    bits: u32,
    spanning: bool,
    count: usize,
}

impl Indices {
    pub(super) fn new(
        ud: &mlua::AnyUserData,
        bits: Option<u32>,
        spanning: bool,
        count: usize,
    ) -> Result<Indices, String> {
        let data = ud
            .borrow::<Array>()
            .map_err(|_| "blocks is an array handle from torch.nbt".to_string())?
            .0
            .clone();
        Indices::of(data, bits, spanning, count)
    }

    fn of(
        data: Arc<Data>,
        bits: Option<u32>,
        spanning: bool,
        count: usize,
    ) -> Result<Indices, String> {
        match (data.as_ref(), bits) {
            (Data::Long(longs), Some(b)) => each_entry(longs, b, count, spanning, 0..0, |_| {})?,
            (Data::Long(_), None) => return Err("a long array needs bits".into()),
            (d, Some(_)) => {
                return Err(format!(
                    "bits is for a long array, not a {} array",
                    d.kind()
                ));
            }
            (d, None) if d.len() < count => {
                return Err(format!(
                    "{count} blocks need {count} entries; the array has {}",
                    d.len()
                ));
            }
            _ => {}
        }
        Ok(Indices {
            data,
            bits: bits.unwrap_or(0),
            spanning,
            count,
        })
    }

    pub(super) fn each(&self, range: std::ops::Range<usize>, mut f: impl FnMut(u32)) {
        match self.data.as_ref() {
            Data::Long(longs) => {
                let _ = each_entry(longs, self.bits, self.count, self.spanning, range, f);
            }
            Data::Unpacked(v) => v[range].iter().for_each(|&n| f(n)),
            Data::Int(v) => v[range].iter().for_each(|&n| f(n as u32)),
            Data::Byte(v) => v[range].iter().for_each(|&n| f(n as u8 as u32)),
        }
    }

    pub(super) fn get(&self, i: usize) -> u32 {
        if i >= self.count {
            return 0;
        }
        match self.data.as_ref() {
            Data::Long(longs) => entry(longs, self.bits, self.spanning, i),
            Data::Unpacked(v) => v.get(i).copied().unwrap_or(0),
            Data::Int(v) => v.get(i).map_or(0, |&n| n as u32),
            Data::Byte(v) => v.get(i).map_or(0, |&n| n as u8 as u32),
        }
    }
}

fn array(lua: &Lua, d: Data) -> mlua::Result<Value> {
    Ok(Value::UserData(lua.create_userdata(Array(Arc::new(d)))?))
}

fn unpack(longs: &[i64], bits: u32, count: usize, spanning: bool) -> Result<Vec<u32>, String> {
    let mut out = Vec::with_capacity(count);
    each_entry(longs, bits, count, spanning, 0..count, |v| out.push(v))?;
    Ok(out)
}

fn each_entry(
    longs: &[i64],
    bits: u32,
    count: usize,
    spanning: bool,
    range: std::ops::Range<usize>,
    mut f: impl FnMut(u32),
) -> Result<(), String> {
    if range.end > count {
        return Err(format!(
            "entries {} to {} are past the {count} there are",
            range.start + 1,
            range.end
        ));
    }
    if !(1..=32).contains(&bits) {
        return Err(format!("bits is 1 to 32, not {bits}"));
    }
    let per_long = (64 / bits) as usize;
    let needed = if spanning {
        (count * bits as usize).div_ceil(64)
    } else {
        count.div_ceil(per_long)
    };
    if needed > longs.len() {
        return Err(format!(
            "{count} entries of {bits} bits need {needed} longs; the array has {}",
            longs.len()
        ));
    }
    for i in range {
        f(entry(longs, bits, spanning, i));
    }
    Ok(())
}

fn entry(longs: &[i64], bits: u32, spanning: bool, i: usize) -> u32 {
    let mask = if bits == 32 {
        u32::MAX as u64
    } else {
        (1u64 << bits) - 1
    };
    let v = if spanning {
        let bit = i * bits as usize;
        let (k, shift) = (bit / 64, (bit % 64) as u32);
        let lo = (longs[k] as u64) >> shift;
        let hi = if shift + bits > 64 {
            (longs[k + 1] as u64) << (64 - shift)
        } else {
            0
        };
        (lo | hi) & mask
    } else {
        let per_long = (64 / bits) as usize;
        let (k, slot) = (i / per_long, (i % per_long) as u32);
        ((longs[k] as u64) >> (slot * bits)) & mask
    };
    v as u32
}

fn packed_counts(
    longs: &[i64],
    bits: u32,
    count: usize,
    spanning: bool,
    range: std::ops::Range<usize>,
) -> Result<Vec<(u32, u64)>, String> {
    if bits <= 16 {
        let mut flat = vec![0u64; 1 << bits];
        each_entry(longs, bits, count, spanning, range, |v| {
            flat[v as usize] += 1
        })?;
        return Ok(flat
            .into_iter()
            .enumerate()
            .filter(|(_, n)| *n > 0)
            .map(|(v, n)| (v as u32, n))
            .collect());
    }
    let mut map: HashMap<u32, u64> = HashMap::new();
    each_entry(longs, bits, count, spanning, range, |v| {
        *map.entry(v).or_default() += 1
    })?;
    Ok(map.into_iter().collect())
}

impl UserData for Array {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Len, |_, a, ()| Ok(a.0.len()));
        methods.add_method("len", |_, a, ()| Ok(a.0.len()));
        methods.add_method("kind", |_, a, ()| Ok(a.0.kind()));
        methods.add_method("get", |_, a, i: f64| {
            if i.fract() != 0.0 || i < 1.0 {
                return Ok(None);
            }
            Ok(a.0.get(i as usize - 1))
        });
        methods.add_method(
            "unpack",
            |lua, a, (bits, count, spanning): (u32, usize, Option<bool>)| {
                let Data::Long(longs) = a.0.as_ref() else {
                    return Err(Error::runtime(format!(
                        "array:unpack works on a long array, not a {} array",
                        a.0.kind()
                    )));
                };
                if count > MAX_UNPACK {
                    return Err(Error::runtime(format!(
                        "array:unpack: at most {MAX_UNPACK} entries"
                    )));
                }
                let out = unpack(longs, bits, count, spanning.unwrap_or(true))
                    .map_err(|e| Error::runtime(format!("array:unpack: {e}")))?;
                array(lua, Data::Unpacked(out))
            },
        );
        type CountArgs = (u32, usize, Option<bool>, Option<usize>, Option<usize>);
        methods.add_method(
            "counts",
            |lua, a, (bits, count, spanning, first, n): CountArgs| {
                let Data::Long(longs) = a.0.as_ref() else {
                    return Err(Error::runtime(format!(
                        "array:counts works on a long array, not a {} array",
                        a.0.kind()
                    )));
                };
                let start = first.unwrap_or(1).max(1) - 1;
                let end = n.map_or(count, |n| start.saturating_add(n).min(count));
                let counts = packed_counts(
                    longs,
                    bits,
                    count,
                    spanning.unwrap_or(true),
                    start..end.max(start),
                )
                .map_err(|e| Error::runtime(format!("array:counts: {e}")))?;
                let t = lua.create_table_with_capacity(0, counts.len())?;
                for (v, n) in counts {
                    t.raw_set(v as f64, n as f64)?;
                }
                Ok(t)
            },
        );
        methods.add_method(
            "cells",
            |_, a, (buf, at, spec): (mlua::Buffer, usize, Table)| {
                cells(&a.0, &buf, at, &spec)
                    .map_err(|e| Error::runtime(format!("array:cells: {e}")))
            },
        );
        type VarintArgs = (usize, Option<usize>, Option<mlua::AnyUserData>);
        methods.add_method("varints", |lua, a, (count, from, out): VarintArgs| {
            let Data::Byte(bytes) = a.0.as_ref() else {
                return Err(Error::runtime(format!(
                    "array:varints works on a byte array, not a {} array",
                    a.0.kind()
                )));
            };
            if count > MAX_UNPACK {
                return Err(Error::runtime(format!(
                    "array:varints: at most {MAX_UNPACK} entries"
                )));
            }
            let fail = |e: String| Error::runtime(format!("array:varints: {e}"));
            let start = from.unwrap_or(1).max(1) - 1;
            if let Some(ud) = out {
                let mut held = ud.borrow_mut::<Array>()?;
                let Data::Unpacked(v) = Arc::make_mut(&mut held.0) else {
                    return Err(fail("the handle to add to is not an unpacked array".into()));
                };
                if v.len().saturating_add(count) > MAX_VARINTS {
                    return Err(fail(format!("at most {MAX_VARINTS} entries in one handle")));
                }
                let next = varints(bytes, start, count, v).map_err(fail)?;
                drop(held);
                return Ok((Value::UserData(ud), next + 1));
            }
            let room = if from.is_some() {
                bytes.len().saturating_sub(start).min(MAX_VARINTS)
            } else {
                count
            };
            let mut v = Vec::with_capacity(room);
            let next = varints(bytes, start, count, &mut v).map_err(fail)?;
            Ok((array(lua, Data::Unpacked(v))?, next + 1))
        });
        methods.add_method(
            "histogram",
            |lua, a, (first, n): (Option<usize>, Option<usize>)| {
                let len = a.0.len();
                let start = first.unwrap_or(1).max(1) - 1;
                let end = n
                    .map_or(len, |n| start.saturating_add(n))
                    .min(len)
                    .max(start.min(len));
                let range = start.min(len)..end;
                let mut counts: HashMap<i64, u64> = HashMap::new();
                let mut add = |v: i64| *counts.entry(v).or_default() += 1;
                match a.0.as_ref() {
                    Data::Byte(v) => v[range].iter().for_each(|&n| add(n as i64)),
                    Data::Int(v) => v[range].iter().for_each(|&n| add(n as i64)),
                    Data::Long(v) => v[range].iter().for_each(|&n| add(n)),
                    Data::Unpacked(v) => v[range].iter().for_each(|&n| add(n as i64)),
                }
                let t = lua.create_table_with_capacity(0, counts.len())?;
                for (v, n) in counts {
                    t.raw_set(v as f64, n as f64)?;
                }
                Ok(t)
            },
        );
        methods.add_method(
            "mcedit",
            |lua, a, (data, add): (mlua::AnyUserData, Option<mlua::AnyUserData>)| {
                let blocks = bytes_of(&a.0, "Blocks")?;
                if blocks.len() > MAX_UNPACK {
                    return Err(Error::runtime(format!(
                        "array:mcedit: at most {MAX_UNPACK} entries"
                    )));
                }
                let data = data.borrow::<Array>()?;
                let add = add.as_ref().map(|u| u.borrow::<Array>()).transpose()?;
                let out = mcedit_ids(
                    blocks,
                    bytes_of(&data.0, "Data")?,
                    match &add {
                        Some(a) => bytes_of(&a.0, "AddBlocks")?,
                        None => &[],
                    },
                );
                array(lua, Data::Unpacked(out))
            },
        );
        methods.add_method("find", |lua, a, set: Table| {
            let mut wanted = std::collections::HashSet::new();
            for pair in set.pairs::<f64, Value>() {
                let (k, v) = pair?;
                if !matches!(v, Value::Nil | Value::Boolean(false)) && k.fract() == 0.0 && k >= 0.0
                {
                    wanted.insert(k as u32);
                }
            }
            let mut found = Vec::new();
            a.0.each_index("array:find", |i, v| {
                if wanted.contains(&v) {
                    found.push(i + 1);
                }
            })
            .map_err(Error::runtime)?;
            lua.create_sequence_from(found)
        });
        methods.add_method("remap", |lua, a, map: Table| {
            let mut to = HashMap::new();
            for pair in map.pairs::<f64, f64>() {
                let (k, v) = pair?;
                if k.fract() == 0.0
                    && k >= 0.0
                    && v.fract() == 0.0
                    && (0.0..=f64::from(u32::MAX)).contains(&v)
                {
                    to.insert(k as u32, v as u32);
                }
            }
            let mut out = Vec::with_capacity(a.0.len());
            a.0.each_index("array:remap", |_, v| {
                out.push(to.get(&v).copied().unwrap_or(0))
            })
            .map_err(Error::runtime)?;
            array(lua, Data::Unpacked(out))
        });
        methods.add_method_mut("set", |_, a, (i, v): (f64, f64)| {
            if !matches!(a.0.as_ref(), Data::Unpacked(_)) {
                return Err(Error::runtime(format!(
                    "array:set works on an unpacked array, not a {} array",
                    a.0.kind()
                )));
            }
            if v.fract() != 0.0 || !(0.0..=f64::from(u32::MAX)).contains(&v) {
                return Err(Error::runtime(format!(
                    "array:set: {v} is not a whole number 0 to 2^32 - 1"
                )));
            }
            let len = a.0.len();
            if i.fract() != 0.0 || i < 1.0 || i > len as f64 {
                return Err(Error::runtime(format!(
                    "array:set: entry {i} is not 1 to {len}"
                )));
            }
            if let Data::Unpacked(out) = Arc::make_mut(&mut a.0) {
                out[i as usize - 1] = v as u32;
            }
            Ok(())
        });
    }
}

fn cells(data: &Arc<Data>, buf: &mlua::Buffer, at: usize, spec: &Table) -> Result<usize, String> {
    let int3 = |name: &str| -> Result<[usize; 3], String> {
        let t: Table = spec
            .raw_get(name)
            .map_err(|_| format!("{name} is {{ x, y, z }}"))?;
        let axis = |a: &str| {
            t.raw_get::<usize>(a)
                .map_err(|_| format!("{name}.{a} is a whole number, 0 or more"))
        };
        Ok([axis("x")?, axis("y")?, axis("z")?])
    };
    let volume = |d: [usize; 3]| {
        d[0].checked_mul(d[1])
            .and_then(|v| v.checked_mul(d[2]))
            .ok_or("too many cells")
    };
    let (size, from, dims) = (int3("size")?, int3("from")?, int3("dims")?);
    if (0..3).any(|a| from[a].checked_add(dims[a]).is_none_or(|end| end > size[a])) {
        return Err("the box reaches past size".into());
    }
    let n = volume(dims)?;
    if n > MAX_UNPACK {
        return Err(format!("at most {MAX_UNPACK} cells in one call"));
    }
    if at.checked_add(n * 2).is_none_or(|end| end > buf.len()) {
        return Err(format!(
            "{n} cells from byte {at} do not fit the buffer's {} bytes",
            buf.len()
        ));
    }
    let bits = spec
        .raw_get::<Option<u32>>("bits")
        .map_err(|e| e.to_string())?;
    let spanning = spec
        .raw_get::<Option<bool>>("spanning")
        .map_err(|e| e.to_string())?
        .unwrap_or(true);
    let indices = Indices::of(data.clone(), bits, spanning, volume(size)?)?;

    let map: Table = spec
        .raw_get("map")
        .map_err(|_| "map is a table of index to index".to_string())?;
    let mut to: Vec<u16> = Vec::new();
    for pair in map.pairs::<usize, u16>() {
        let (k, v) = pair.map_err(|e| format!("map: {e}"))?;
        if k > usize::from(u16::MAX) || v == NO_CELL {
            return Err(format!("map: {k} to {v} is past the 65535 an entry holds"));
        }
        if to.len() <= k {
            to.resize(k + 1, NO_CELL);
        }
        to[k] = v;
    }

    let mut out: Vec<u8> = Vec::with_capacity(n * 2);
    let mut unmapped = 0;
    for y in from[1]..from[1] + dims[1] {
        for z in from[2]..from[2] + dims[2] {
            let first = (y * size[2] + z) * size[0] + from[0];
            indices.each(first..first + dims[0], |v| {
                let cell = to.get(v as usize).copied().unwrap_or(NO_CELL);
                unmapped += usize::from(cell == NO_CELL);
                out.extend_from_slice(&cell.to_le_bytes());
            });
        }
    }
    buf.write_bytes(at, &out);
    Ok(unmapped)
}

fn varints(bytes: &[i8], start: usize, count: usize, out: &mut Vec<u32>) -> Result<usize, String> {
    let end = out.len() + count;
    let mut next = start;
    while out.len() < end {
        let (mut value, mut shift) = (0u32, 0u32);
        loop {
            let b = *bytes
                .get(next)
                .ok_or_else(|| format!("ends after {} of {end} entries", out.len()))?
                as u8;
            next += 1;
            if shift > 28 {
                return Err(format!("entry {} is longer than 5 bytes", out.len() + 1));
            }
            value |= u32::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                break;
            }
            shift += 7;
        }
        out.push(value);
    }
    Ok(next)
}

fn read_file(path: PathBuf) -> Result<NbtCompound, String> {
    #[cfg(not(target_arch = "wasm32"))]
    let raw = {
        let mut raw = Vec::new();
        std::fs::File::open(&path)
            .and_then(|f| f.take(MAX_FILE + 1).read_to_end(&mut raw))
            .map_err(|e| e.to_string())?;
        raw
    };
    #[cfg(target_arch = "wasm32")]
    let raw = crate::platform::packfs::read(&path).map_err(|e| e.to_string())?;
    if raw.len() as u64 > MAX_FILE {
        return Err(format!("the file is over {} MiB", MAX_FILE >> 20));
    }
    let bytes = if raw.starts_with(&[0x1f, 0x8b]) {
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(raw.as_slice())
            .take(MAX_INFLATED + 1)
            .read_to_end(&mut out)
            .map_err(|e| format!("not valid gzip: {e}"))?;
        if out.len() as u64 > MAX_INFLATED {
            return Err(format!("inflates past {} MiB", MAX_INFLATED >> 20));
        }
        out
    } else {
        raw
    };
    let nbt = simdnbt::owned::read(&mut std::io::Cursor::new(bytes.as_slice()))
        .map_err(|e| format!("not NBT: {e}"))?;
    Ok(if nbt.is_some() {
        nbt.unwrap().as_compound()
    } else {
        NbtCompound::default()
    })
}

struct Slot;

impl Drop for Slot {
    fn drop(&mut self) {
        READING.fetch_sub(1, Relaxed);
    }
}

pub(super) fn table(lua: &Lua, ctx: &Arc<Ctx>) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.raw_set(
        "read",
        game_fn(lua, ctx, "torch.nbt.read", |_, ctx, path: String| {
            let what = "torch.nbt.read";
            let (k, _) = ctx.caller(what)?;
            let file = match super::fs::existing_file(ctx, &path, what)? {
                Ok(file) => file,
                Err(why) => return Ok((None, Some(why))),
            };
            if READING.fetch_add(1, Relaxed) >= MAX_READS {
                READING.fetch_sub(1, Relaxed);
                return Ok((None, Some(format!("{MAX_READS} reads are already running"))));
            }
            let id = ctx.jobs.fetch_add(1, Relaxed) + 1;
            let generation = generation();
            let slot = Slot;
            let read = move || {
                let _slot = slot;
                let result = read_file(file);
                if self::generation() == generation {
                    game::push(Pending::Job {
                        owner: k,
                        id,
                        generation,
                        result: Box::new(JobResult::File(Mutex::new(Some(result)))),
                    });
                }
            };
            #[cfg(target_arch = "wasm32")]
            crate::platform::executor::spawn(async move { read() });
            #[cfg(not(target_arch = "wasm32"))]
            if let Err(e) = std::thread::Builder::new()
                .name("lua-nbt".to_string())
                .spawn(read)
            {
                return Ok((None, Some(format!("could not start the read: {e}"))));
            }
            Ok((Some(id), None))
        })?,
    )?;
    t.raw_set(
        "write",
        game_fn(
            lua,
            ctx,
            "torch.nbt.write",
            |_, ctx, (path, root, gzip): (String, Table, Option<bool>)| {
                let what = "torch.nbt.write";
                let target = match super::fs::writable(ctx, &path, what)? {
                    Ok(target) => target,
                    Err(why) => return Ok((None, Some(why))),
                };
                let compound = lua_to_compound(&root, "root")
                    .map_err(|e| Error::runtime(format!("{what}: {e}")))?;
                let bytes = encode_file(compound, gzip.unwrap_or(false))?;
                if bytes.len() > super::fs::MAX_IO {
                    return Ok((
                        None,
                        Some(format!(
                            "the file would be over {} MiB",
                            super::fs::MAX_IO >> 20
                        )),
                    ));
                }
                match super::fs::write_to(&target, &bytes) {
                    Ok(()) => Ok((Some(true), None)),
                    Err(why) => Ok((None, Some(why))),
                }
            },
        )?,
    )?;
    t.set_readonly(true);
    Ok(t)
}

fn encode_file(root: NbtCompound, gzip: bool) -> mlua::Result<Vec<u8>> {
    let mut raw = Vec::new();
    simdnbt::owned::BaseNbt::new("", root).write(&mut raw);
    if !gzip {
        return Ok(raw);
    }
    let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    std::io::Write::write_all(&mut z, &raw)
        .and_then(|()| z.finish())
        .map_err(|e| Error::runtime(format!("torch.nbt.write: gzip: {e}")))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{Data, Indices, mcedit_ids, unpack, varints};

    #[test]
    fn written_file_reads_back() {
        let lua = mlua::Lua::new();
        let t: mlua::Table = lua.load(r#"return { name = "x", n = 3, big = 5000000000, f = 1.5, on = true, l = { 1, 2 } }"#).eval().unwrap();
        for gzip in [false, true] {
            let c = super::lua_to_compound(&t, "root").unwrap();
            let bytes = super::encode_file(c.clone(), gzip).unwrap();
            assert_eq!(gzip, bytes.starts_with(&[0x1f, 0x8b]));
            let file =
                std::env::temp_dir().join(format!("nbt-write-test-{}-{gzip}", std::process::id()));
            std::fs::write(&file, &bytes).unwrap();
            let back = super::read_file(file.clone()).unwrap();
            let _ = std::fs::remove_file(&file);
            assert_eq!(back, c);
        }
    }

    #[test]
    fn mcedit_ids_join_add_blocks_and_meta() {
        let out = mcedit_ids(&[0x35, 0x01, 0x04], &[2, 0x7f], &[0x21]);
        assert_eq!(out, vec![0x135 << 4 | 2, 0x201 << 4 | 15, 4 << 4]);
    }

    #[test]
    fn get_matches_each() {
        let longs = vec![
            0x0123_4567_89ab_cdefi64,
            -0x0fed_cba9_8765_4321,
            0x5555_aaaa_3333_cccc,
            -1,
        ];
        let cases = [
            (Data::Long(longs.clone()), 5, true, 51),
            (Data::Long(longs.clone()), 5, false, 48),
            (Data::Long(longs.clone()), 7, true, 36),
            (Data::Long(longs), 7, false, 36),
            (Data::Unpacked(vec![0, 7, 70_000, 3]), 0, false, 4),
            (Data::Int(vec![1, -2, 300]), 0, false, 3),
            (Data::Byte(vec![1, -2, 127]), 0, false, 3),
        ];
        for (data, bits, spanning, count) in cases {
            let ix = Indices {
                data: Arc::new(data),
                bits,
                spanning,
                count,
            };
            let mut all = Vec::new();
            ix.each(0..count, |v| all.push(v));
            assert_eq!(all.len(), count);
            for (i, &v) in all.iter().enumerate() {
                assert_eq!(ix.get(i), v, "entry {i}, bits {bits}, spanning {spanning}");
            }
            assert_eq!(ix.get(count), 0);
        }
    }

    #[test]
    fn varints_read_one_and_two_bytes() {
        let bytes = [0x05i8, 0x80u8 as i8, 0x01, 0x7f];
        let mut out = Vec::new();
        assert_eq!(varints(&bytes, 0, 3, &mut out).unwrap(), 4);
        assert_eq!(out, vec![5, 128, 127]);
        assert!(varints(&bytes, 0, 4, &mut Vec::new()).is_err());
    }

    #[test]
    fn varints_resume_where_they_stopped() {
        let bytes = [0x05i8, 0x80u8 as i8, 0x01, 0x7f];
        let mut out = Vec::new();
        let next = varints(&bytes, 0, 2, &mut out).unwrap();
        assert_eq!(next, 3);
        assert_eq!(varints(&bytes, next, 1, &mut out).unwrap(), 4);
        assert_eq!(out, vec![5, 128, 127]);
    }

    #[test]
    fn cells_copy_a_mapped_box() {
        let lua = mlua::Lua::new();
        let data = Arc::new(Data::Unpacked((0..12).collect()));
        let spec: mlua::Table = lua
            .load(
                "return { size = { x = 3, y = 2, z = 2 }, from = { x = 1, y = 0, z = 1 }, dims = { x = 2, y = 2, z = 1 }, \
                 map = { [4] = 40, [5] = 50, [11] = 110 } }",
            )
            .eval()
            .unwrap();
        let buf = lua.create_buffer([0u8; 10]).unwrap();
        assert_eq!(super::cells(&data, &buf, 2, &spec).unwrap(), 1);
        let got: Vec<u16> = buf
            .to_vec()
            .chunks(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        assert_eq!(got, vec![0, 40, 50, u16::MAX, 110]);
        assert!(super::cells(&data, &buf, 4, &spec).is_err());
    }

    #[test]
    fn spanning_entries_cross_longs() {
        let longs = [(0b111i64 << 62) | 0b10, 0b1];
        let out = unpack(&longs, 3, 22, true).unwrap();
        assert_eq!(out[0], 0b010);
        assert_eq!(out[20], 0b100);
        assert_eq!(out[21], 0b011);
    }

    #[test]
    fn padded_entries_stay_in_their_long() {
        let longs = [0b11_01i64, 0b10];
        let out = unpack(&longs, 30, 3, false).unwrap();
        assert_eq!(out, vec![0b1101, 0, 0b10]);
    }
}
