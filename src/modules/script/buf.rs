use mlua::{AnyUserData, Error, Lua, Table, UserData, UserDataMethods};

use super::game::{parse_uuid, uuid_text};
use super::packets::SEND_CAP;
use crate::util::wire::{Reader as Wire, write_varint, write_varlong};

const HORIZONTAL_BITS: u32 = 26;
const Y_BITS: u32 = 12;
const X_OFFSET: u32 = Y_BITS + HORIZONTAL_BITS;
const Z_OFFSET: u32 = Y_BITS;

const LONG_END: f64 = 9_223_372_036_854_775_808.0;

fn whole(v: f64, lo: f64, hi: f64, what: &str) -> mlua::Result<i64> {
    if v.is_finite() && v.fract() == 0.0 && v >= lo && v <= hi {
        Ok(v as i64)
    } else {
        Err(Error::runtime(format!(
            "writer:{what} takes a whole number from {lo} to {hi}, not {v}"
        )))
    }
}

fn long(v: f64, what: &str) -> mlua::Result<i64> {
    if v.is_finite() && v.fract() == 0.0 && v >= -LONG_END && v < LONG_END {
        Ok(v as i64)
    } else {
        Err(Error::runtime(format!(
            "writer:{what} takes a whole number inside a 64-bit long, not {v}"
        )))
    }
}

struct Writer(Vec<u8>);

impl Writer {
    fn push(&mut self, bytes: &[u8]) -> mlua::Result<()> {
        if self.0.len() + bytes.len() > SEND_CAP {
            return Err(Error::runtime(format!(
                "writer: more than {} MiB",
                SEND_CAP >> 20
            )));
        }
        self.0.extend_from_slice(bytes);
        Ok(())
    }
}

macro_rules! write_method {
    ($methods:ident, $name:literal, $args:ty, |$out:ident, $a:pat_param| $body:block) => {
        $methods.add_function($name, |_, (ud, $a): (AnyUserData, $args)| {
            let mut $out: Vec<u8> = Vec::new();
            $body
            ud.borrow_mut::<Writer>()?.push(&$out)?;
            Ok(ud)
        });
    };
}

impl UserData for Writer {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        write_method!(methods, "byte", f64, |out, v| {
            out.push(whole(v, -128.0, 255.0, "byte")? as u8);
        });
        write_method!(methods, "bool", bool, |out, v| {
            out.push(u8::from(v));
        });
        write_method!(methods, "short", f64, |out, v| {
            out.extend((whole(v, -32768.0, 65535.0, "short")? as u16).to_be_bytes());
        });
        write_method!(methods, "int", f64, |out, v| {
            out.extend(
                (whole(v, f64::from(i32::MIN), f64::from(u32::MAX), "int")? as u32).to_be_bytes(),
            );
        });
        write_method!(methods, "long", f64, |out, v| {
            out.extend(long(v, "long")?.to_be_bytes());
        });
        write_method!(methods, "float", f64, |out, v| {
            out.extend((v as f32).to_be_bytes());
        });
        write_method!(methods, "double", f64, |out, v| {
            out.extend(v.to_be_bytes());
        });
        write_method!(methods, "varint", f64, |out, v| {
            write_varint(
                &mut out,
                whole(v, f64::from(i32::MIN), f64::from(u32::MAX), "varint")? as u32 as i32,
            );
        });
        write_method!(methods, "varlong", f64, |out, v| {
            write_varlong(&mut out, long(v, "varlong")?);
        });
        write_method!(methods, "string", mlua::String, |out, s| {
            let bytes = s.as_bytes();
            let len = i32::try_from(bytes.len())
                .map_err(|_| Error::runtime("writer:string: too long"))?;
            write_varint(&mut out, len);
            out.extend_from_slice(&bytes);
        });
        write_method!(methods, "blockpos", (f64, f64, f64), |out, (x, y, z)| {
            let h = f64::from(1u32 << (HORIZONTAL_BITS - 1));
            let v = f64::from(1u32 << (Y_BITS - 1));
            let x = whole(x, -h, h - 1.0, "blockpos")?;
            let y = whole(y, -v, v - 1.0, "blockpos")?;
            let z = whole(z, -h, h - 1.0, "blockpos")?;
            let mask = |bits: u32| (1i64 << bits) - 1;
            let packed = (x & mask(HORIZONTAL_BITS)) << X_OFFSET
                | (z & mask(HORIZONTAL_BITS)) << Z_OFFSET
                | (y & mask(Y_BITS));
            out.extend(packed.to_be_bytes());
        });
        write_method!(methods, "uuid", String, |out, s| {
            out.extend(parse_uuid(&s, "writer:uuid")?.to_be_bytes());
        });
        write_method!(methods, "bytes", mlua::String, |out, s| {
            out.extend_from_slice(&s.as_bytes());
        });
        methods.add_method("result", |lua, w, ()| lua.create_string(&w.0));
        methods.add_method("len", |_, w, ()| Ok(w.0.len()));
    }
}

struct Reader {
    bytes: Vec<u8>,
    pos: usize,
}

impl Reader {
    fn read<T>(&mut self, f: impl FnOnce(&mut Wire) -> Option<T>) -> Option<T> {
        let (v, n) = {
            let mut w = Wire::new(&self.bytes[self.pos..]);
            let v = f(&mut w)?;
            (v, w.pos())
        };
        self.pos += n;
        Some(v)
    }
}

impl UserData for Reader {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method_mut("byte", |_, r, ()| Ok(r.read(|w| w.u8()).map(|b| b as i8)));
        methods.add_method_mut("ubyte", |_, r, ()| Ok(r.read(|w| w.u8())));
        methods.add_method_mut("bool", |_, r, ()| Ok(r.read(|w| w.u8()).map(|b| b != 0)));
        methods.add_method_mut("short", |_, r, ()| {
            Ok(r.read(|w| w.u16()).map(|v| v as i16))
        });
        methods.add_method_mut("ushort", |_, r, ()| Ok(r.read(|w| w.u16())));
        methods.add_method_mut("int", |_, r, ()| Ok(r.read(|w| w.i32())));
        methods.add_method_mut("long", |_, r, ()| {
            Ok(r.read(|w| w.u64()).map(|v| v as i64 as f64))
        });
        methods.add_method_mut("float", |_, r, ()| {
            Ok(r.read(|w| w.i32())
                .map(|v| f64::from(f32::from_bits(v as u32))))
        });
        methods.add_method_mut("double", |_, r, ()| {
            Ok(r.read(|w| w.u64()).map(f64::from_bits))
        });
        methods.add_method_mut("varint", |_, r, ()| Ok(r.read(|w| w.varint())));
        methods.add_method_mut("varlong", |_, r, ()| {
            Ok(r.read(|w| w.varlong()).map(|v| v as f64))
        });
        methods.add_method_mut("string", |lua, r, ()| {
            match r.read(|w| {
                let n = w.count()?;
                w.take(n).map(<[u8]>::to_vec)
            }) {
                Some(b) => Ok(Some(lua.create_string(b)?)),
                None => Ok(None),
            }
        });
        methods.add_method_mut("blockpos", |_, r, ()| {
            let Some(v) = r.read(|w| w.u64()).map(|v| v as i64) else {
                return Ok((None, None, None));
            };
            let x = v >> X_OFFSET;
            let y = v << (64 - Y_BITS) >> (64 - Y_BITS);
            let z = v << (64 - Z_OFFSET - HORIZONTAL_BITS) >> (64 - HORIZONTAL_BITS);
            Ok((Some(x as i32), Some(y as i32), Some(z as i32)))
        });
        methods.add_method_mut("uuid", |_, r, ()| Ok(r.read(|w| w.uuid()).map(uuid_text)));
        methods.add_method_mut("bytes", |lua, r, n: usize| {
            match r.read(|w| w.take(n).map(<[u8]>::to_vec)) {
                Some(b) => Ok(Some(lua.create_string(b)?)),
                None => Ok(None),
            }
        });
        methods.add_method_mut("rest", |lua, r, ()| {
            let rest = lua.create_string(&r.bytes[r.pos..])?;
            r.pos = r.bytes.len();
            Ok(rest)
        });
        methods.add_method("pos", |_, r, ()| Ok(r.pos + 1));
        methods.add_method("remaining", |_, r, ()| Ok(r.bytes.len() - r.pos));
    }
}

pub(super) fn add(lua: &Lua, t: &Table) -> mlua::Result<()> {
    t.raw_set(
        "writer",
        lua.create_function(|_, ()| Ok(Writer(Vec::new())))?,
    )?;
    t.raw_set(
        "reader",
        lua.create_function(|_, (s, at): (mlua::String, Option<usize>)| {
            let bytes = s.as_bytes().to_vec();
            let pos = at.unwrap_or(1).max(1) - 1;
            if pos > bytes.len() {
                return Err(Error::runtime(format!(
                    "torch.net.reader: byte {} is past the end",
                    pos + 1
                )));
            }
            Ok(Reader { bytes, pos })
        })?,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use mlua::Lua;

    #[test]
    fn reader_reads_what_writer_wrote() {
        let lua = Lua::new();
        let net = lua.create_table().unwrap();
        super::add(&lua, &net).unwrap();
        lua.globals().set("net", net).unwrap();
        lua.load(
            r#"
            local w = net.writer()
            w:varint(300):varint(-1):string("a:b"):blockpos(-5, -64, 7):bool(true)
             :uuid("00000000-0000-0007-0000-000000000009"):float(1.5):short(-2):byte(255):long(-3)
            local r = net.reader(w:result())
            assert(r:varint() == 300)
            assert(r:varint() == -1)
            assert(r:string() == "a:b")
            local x, y, z = r:blockpos()
            assert(x == -5 and y == -64 and z == 7, x .. " " .. y .. " " .. z)
            assert(r:bool() == true)
            assert(r:uuid() == "00000000-0000-0007-0000-000000000009")
            assert(r:float() == 1.5)
            assert(r:short() == -2)
            assert(r:byte() == -1)
            assert(r:long() == -3)
            assert(r:remaining() == 0 and r:int() == nil and r:pos() == #w:result() + 1)
            "#,
        )
        .exec()
        .unwrap();
    }

    #[test]
    fn blockpos_matches_as_long() {
        let lua = Lua::new();
        let net = lua.create_table().unwrap();
        super::add(&lua, &net).unwrap();
        let w: mlua::AnyUserData = net
            .get::<mlua::Function>("writer")
            .unwrap()
            .call(())
            .unwrap();
        let w: mlua::AnyUserData = w.call_method("blockpos", (1.0, 2.0, 3.0)).unwrap();
        let s: mlua::String = w.call_method("result", ()).unwrap();
        let want = (1i64 << 38) | (3i64 << 12) | 2;
        assert_eq!(&*s.as_bytes(), &want.to_be_bytes());
    }
}
