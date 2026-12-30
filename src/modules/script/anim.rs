use std::sync::Arc;

use mlua::{Error, Lua, Table, UserData, UserDataRef, Value};

use super::api::Ctx;
use super::game::{game_fn, whole};
use super::render::{known, point};
use crate::renderer::hand_clips::{self, Clip, Key};

const MAX_KEYS: usize = 128;
const MAX_TICKS: i64 = 200;

struct Handle(Arc<Clip>);

impl UserData for Handle {}

pub(super) fn table(lua: &Lua, ctx: &Arc<Ctx>) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.raw_set(
        "clip",
        game_fn(lua, ctx, "torch.anim.clip", |_, _, spec: Table| {
            Ok(Handle(Arc::new(read(&spec)?)))
        })?,
    )?;
    t.raw_set(
        "bind",
        game_fn(
            lua,
            ctx,
            "torch.anim.bind",
            |_, ctx, (slot, clip): (String, Option<UserDataRef<Handle>>)| {
                let what = "torch.anim.bind";
                if slot != "attack" {
                    return Err(Error::runtime(format!(
                        "{what}: unknown slot `{slot}`; the one there is is attack"
                    )));
                }
                let (k, _) = ctx.caller(what)?;
                hand_clips::bind(k, clip.map(|c| c.0.clone()));
                Ok(())
            },
        )?,
    )?;
    t.set_readonly(true);
    Ok(t)
}

fn read(spec: &Table) -> mlua::Result<Clip> {
    let what = "torch.anim.clip";
    known(spec, &["duration", "keys"], what)?;
    let duration = match spec.raw_get::<Option<f64>>("duration")? {
        None => None,
        Some(d) => match whole(d, "torch.anim.clip: `duration`")? {
            d @ 1..=MAX_TICKS => Some(d as i32),
            d => {
                return Err(Error::runtime(format!(
                    "{what}: duration ({d}) is 1 to {MAX_TICKS} ticks"
                )));
            }
        },
    };
    let list = spec
        .raw_get::<Option<Table>>("keys")?
        .ok_or_else(|| Error::runtime(format!("{what}: `keys` is required")))?;
    let count = list.raw_len();
    if !(2..=MAX_KEYS).contains(&count) {
        return Err(Error::runtime(format!(
            "{what}: {count} keys; 2 to {MAX_KEYS}"
        )));
    }
    let mut keys: Vec<Key> = Vec::with_capacity(count);
    for i in 1..=count {
        let at = format!("{what}: keys[{i}]");
        let key: Table = list.raw_get(i)?;
        known(&key, &["t", "pos", "rot"], &at)?;
        let t = key
            .raw_get::<Option<f64>>("t")?
            .filter(|t| (0.0..=1.0).contains(t))
            .ok_or_else(|| Error::runtime(format!("{at}: `t` is a number from 0 to 1")))?
            as f32;
        if keys.last().is_some_and(|k| k.t >= t) {
            return Err(Error::runtime(format!(
                "{at}: `t` must be past the key before it"
            )));
        }
        let part = |name: &str| -> mlua::Result<[f32; 3]> {
            match key.raw_get::<Value>(name)? {
                Value::Nil => Ok([0.0; 3]),
                v => Ok(point(v, name, &at)?.map(|n| n as f32)),
            }
        };
        keys.push(Key {
            t,
            pos: part("pos")?,
            rot: part("rot")?,
        });
    }
    Ok(Clip::new(duration, keys))
}
