use std::sync::{Arc, Mutex, PoisonError};

use mlua::{Error, Lua, Table, UserData, UserDataMethods, Value};

use super::api::Ctx;
use super::game::game_fn;
use crate::renderer::world_draw::{self, Image, Label, Node, Shape};

const OWNER: &str = "lua";

const PER_MODULE: usize = 4096;
const IMAGES_PER_MODULE: usize = 256;
const IMAGE_RANGE: f64 = 64.0;
const MAX_IMAGE_SIDE: f64 = 256.0;
const LINE_WIDTH: f64 = 0.05;
const MAX_WIDTH: f64 = 1.0;
const DEFAULT_COLOR: u32 = 0x40FF_FFFF;
const LABEL_CHARS: usize = 256;
const LABEL_SCALE_MIN: f64 = 0.25;
const LABEL_SCALE_MAX: f64 = 8.0;

#[derive(Clone)]
enum Item {
    Node(Node),
    Label(Label),
    Image(Image),
}

struct Entry {
    id: u64,
    owner: usize,
    node: Option<Item>,
}

struct Store {
    next: u64,
    entries: Vec<Entry>,
    counts: Vec<u32>,
    dirty: bool,
}

static STORE: Mutex<Store> = Mutex::new(Store {
    next: 0,
    entries: Vec::new(),
    counts: Vec::new(),
    dirty: false,
});

impl Store {
    fn find(&mut self, id: u64) -> Option<&mut Entry> {
        let i = self.entries.binary_search_by_key(&id, |e| e.id).ok()?;
        Some(&mut self.entries[i]).filter(|e| e.node.is_some())
    }

    fn count(&mut self, owner: usize) -> &mut u32 {
        if self.counts.len() <= owner {
            self.counts.resize(owner + 1, 0);
        }
        &mut self.counts[owner]
    }
}

fn store() -> std::sync::MutexGuard<'static, Store> {
    STORE.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn publish() {
    let mut s = store();
    if !std::mem::take(&mut s.dirty) {
        return;
    }
    let mut nodes = Vec::with_capacity(s.entries.len());
    let mut labels = Vec::new();
    let mut images = Vec::new();
    s.entries.retain(|e| match &e.node {
        Some(Item::Node(n)) => {
            nodes.push(*n);
            true
        }
        Some(Item::Label(l)) => {
            labels.push(l.clone());
            true
        }
        Some(Item::Image(i)) => {
            if i.picture.alive() {
                images.push(i.clone());
            }
            true
        }
        None => false,
    });
    world_draw::set(OWNER, nodes);
    world_draw::set_labels(OWNER, labels);
    world_draw::set_images(OWNER, images);
}

pub(super) fn drop_owner(owner: usize) {
    let mut s = store();
    if s.counts.get(owner).is_none_or(|&n| n == 0) {
        return;
    }
    s.counts[owner] = 0;
    for e in s.entries.iter_mut().filter(|e| e.owner == owner) {
        e.node = None;
    }
    s.dirty = true;
}

pub(super) fn clear() {
    let mut s = store();
    s.entries.clear();
    s.counts.clear();
    s.dirty = false;
    world_draw::clear(OWNER);
}

struct Handle(u64);

impl UserData for Handle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("set", |_, h, spec: Table| {
            let mut s = store();
            let Some(e) = s.find(h.0) else {
                return Ok(false);
            };
            let next = match &e.node {
                Some(Item::Label(l)) => {
                    Item::Label(read_label(&spec, Some(l.clone()), "node:set")?)
                }
                Some(Item::Node(n)) => Item::Node(read(&spec, Some(*n), "node:set")?),
                Some(Item::Image(_)) => {
                    return Err(Error::runtime(
                        "node:set: an image cannot be changed; remove it and make another",
                    ));
                }
                None => return Ok(false),
            };
            e.node = Some(next);
            s.dirty = true;
            Ok(true)
        });
        methods.add_method("remove", |_, h, ()| {
            let mut s = store();
            let Some(e) = s.find(h.0) else {
                return Ok(false);
            };
            e.node = None;
            let owner = e.owner;
            *s.count(owner) -= 1;
            s.dirty = true;
            Ok(true)
        });
        methods.add_method("exists", |_, h, ()| Ok(store().find(h.0).is_some()));
    }
}

pub(super) fn number_at(t: &Table, name: &str, i: usize) -> mlua::Result<Option<f64>> {
    match t.raw_get::<Option<f64>>(name)? {
        Some(n) => Ok(Some(n)),
        None => t.raw_get(i),
    }
}

pub(super) fn point(v: Value, key: &str, what: &str) -> mlua::Result<[f64; 3]> {
    let bad = || {
        Error::runtime(format!(
            "{what}: `{key}` is {{ x, y, z }} with finite numbers"
        ))
    };
    let Value::Table(t) = v else {
        return Err(bad());
    };
    let mut out = [0.0; 3];
    for (i, (name, slot)) in ["x", "y", "z"].iter().zip(&mut out).enumerate() {
        let n = number_at(&t, name, i + 1)?.ok_or_else(bad)?;
        if !n.is_finite() {
            return Err(bad());
        }
        *slot = n;
    }
    Ok(out)
}

pub(super) fn known(spec: &Table, fields: &[&str], what: &str) -> mlua::Result<()> {
    for pair in spec.pairs::<String, Value>() {
        let (k, _) = pair?;
        if !fields.contains(&k.as_str()) {
            return Err(Error::runtime(format!(
                "{what}: `{k}` is not one of {}{}",
                fields.join(", "),
                super::api::suggest(&k, fields)
            )));
        }
    }
    Ok(())
}

const BOX_FIELDS: [&str; 5] = ["min", "max", "color", "outline", "through"];
const LINE_FIELDS: [&str; 5] = ["from", "to", "width", "color", "through"];

fn read(spec: &Table, base: Option<Node>, what: &str) -> mlua::Result<Node> {
    let fields: &[&str] = match base.map(|n| n.shape) {
        Some(Shape::Line { .. }) => &LINE_FIELDS,
        _ => &BOX_FIELDS,
    };
    known(spec, fields, what)?;
    let opt_point = |k: &str| -> mlua::Result<Option<[f64; 3]>> {
        match spec.raw_get::<Value>(k)? {
            Value::Nil => Ok(None),
            v => point(v, k, what).map(Some),
        }
    };
    let corners = |lo: [f64; 3], hi: [f64; 3]| Shape::Box {
        min: [lo[0].min(hi[0]), lo[1].min(hi[1]), lo[2].min(hi[2])],
        max: [lo[0].max(hi[0]), lo[1].max(hi[1]), lo[2].max(hi[2])],
    };
    let shape = match base.map(|n| n.shape) {
        None => {
            let (Some(lo), Some(hi)) = (opt_point("min")?, opt_point("max")?) else {
                return Err(Error::runtime(format!("{what}: a box needs min and max")));
            };
            corners(lo, hi)
        }
        Some(Shape::Box { min, max }) => corners(
            opt_point("min")?.unwrap_or(min),
            opt_point("max")?.unwrap_or(max),
        ),
        Some(Shape::Line { from, to, width }) => Shape::Line {
            from: opt_point("from")?.unwrap_or(from),
            to: opt_point("to")?.unwrap_or(to),
            width: width_of(spec, width, what)?,
        },
    };
    let argb = match spec.raw_get::<Option<f64>>("color")? {
        Some(c) if (0.0..=f64::from(u32::MAX)).contains(&c) && c.fract() == 0.0 => c as u32,
        Some(c) => {
            return Err(Error::runtime(format!(
                "{what}: a colour is 0xAARRGGBB, not {c}"
            )));
        }
        None => base.map_or(DEFAULT_COLOR, |n| n.argb),
    };
    let flag = |k: &str, default: bool| -> mlua::Result<bool> {
        Ok(spec.raw_get::<Option<bool>>(k)?.unwrap_or(default))
    };
    Ok(Node {
        shape,
        argb,
        outline: flag("outline", base.map_or(true, |n| n.outline))?,
        through: flag("through", base.is_some_and(|n| n.through))?,
    })
}

const LABEL_FIELDS: [&str; 8] = [
    "pos", "text", "sub", "focus", "distance", "color", "scale", "range",
];

fn label_text(spec: &Table, k: &str, what: &str) -> mlua::Result<Option<std::sync::Arc<str>>> {
    match spec.raw_get::<Value>(k)? {
        Value::Nil => Ok(None),
        Value::String(t) => {
            let t = t.to_string_lossy();
            let cut = t
                .char_indices()
                .nth(LABEL_CHARS)
                .map_or(t.len(), |(i, _)| i);
            Ok(Some(std::sync::Arc::from(&t[..cut])))
        }
        _ => Err(Error::runtime(format!("{what}: `{k}` is a string"))),
    }
}

fn read_label(spec: &Table, base: Option<Label>, what: &str) -> mlua::Result<Label> {
    known(spec, &LABEL_FIELDS, what)?;
    let pos = match (spec.raw_get::<Value>("pos")?, &base) {
        (Value::Nil, Some(b)) => b.pos,
        (Value::Nil, None) => return Err(Error::runtime(format!("{what}: a label needs pos"))),
        (v, _) => point(v, "pos", what)?,
    };
    let text = match (label_text(spec, "text", what)?, &base) {
        (Some(t), _) => t,
        (None, Some(b)) => b.text.clone(),
        (None, None) => return Err(Error::runtime(format!("{what}: a label needs text"))),
    };
    let keep = |k: &str, old: Option<&std::sync::Arc<str>>| -> mlua::Result<std::sync::Arc<str>> {
        Ok(label_text(spec, k, what)?
            .or_else(|| old.cloned())
            .unwrap_or_default())
    };
    let sub = keep("sub", base.as_ref().map(|b| &b.sub))?;
    let focus = keep("focus", base.as_ref().map(|b| &b.focus))?;
    let argb = match spec.raw_get::<Option<f64>>("color")? {
        Some(c) if (0.0..=f64::from(u32::MAX)).contains(&c) && c.fract() == 0.0 => c as u32,
        Some(c) => {
            return Err(Error::runtime(format!(
                "{what}: a colour is 0xAARRGGBB, not {c}"
            )));
        }
        None => base.as_ref().map_or(0xFFFF_FFFF, |b| b.argb),
    };
    let scale = match spec.raw_get::<Option<f64>>("scale")? {
        None => base.as_ref().map_or(1.0, |b| b.scale),
        Some(v) if (LABEL_SCALE_MIN..=LABEL_SCALE_MAX).contains(&v) => v as f32,
        Some(v) => {
            return Err(Error::runtime(format!(
                "{what}: scale is {LABEL_SCALE_MIN} to {LABEL_SCALE_MAX}, not {v}"
            )));
        }
    };
    let range = match spec.raw_get::<Option<f64>>("range")? {
        None => base.as_ref().map_or(0.0, |b| b.range),
        Some(v) if v >= 0.0 && v.is_finite() => v as f32,
        Some(v) => {
            return Err(Error::runtime(format!(
                "{what}: range is 0 (no limit) or more blocks, not {v}"
            )));
        }
    };
    let distance = spec
        .raw_get::<Option<bool>>("distance")?
        .unwrap_or(base.as_ref().is_some_and(|b| b.distance));
    Ok(Label {
        pos,
        text,
        sub,
        focus,
        distance,
        argb,
        scale,
        range,
    })
}

fn width_of(spec: &Table, default: f64, what: &str) -> mlua::Result<f64> {
    match spec.raw_get::<Option<f64>>("width")? {
        None => Ok(default),
        Some(w) if w > 0.0 && w <= MAX_WIDTH => Ok(w),
        Some(w) => Err(Error::runtime(format!(
            "{what}: width is above 0 and at most {MAX_WIDTH}, not {w}"
        ))),
    }
}

const IMAGE_FIELDS: [&str; 7] = [
    "image", "pos", "size", "rotation", "light", "alpha", "range",
];

fn read_image(spec: &Table, what: &str) -> mlua::Result<Image> {
    known(spec, &IMAGE_FIELDS, what)?;
    let bad = |why: String| Error::runtime(format!("{what}: {why}"));
    let size = |v: Option<Table>| -> mlua::Result<[f32; 2]> {
        let t = v.ok_or_else(|| bad("an image needs size, { w, h }".into()))?;
        let side = |name: &str, i: usize| match number_at(&t, name, i)? {
            Some(n) if n > 0.0 && n <= MAX_IMAGE_SIDE => Ok(n as f32),
            _ => Err(bad(format!(
                "size is {{ w, h }}, each above 0 and at most {MAX_IMAGE_SIDE} blocks"
            ))),
        };
        Ok([side("w", 1)?, side("h", 2)?])
    };
    let mut rotation = [0.0f32; 3];
    if let Some(t) = spec.raw_get::<Option<Table>>("rotation")? {
        for (i, (name, slot)) in ["yaw", "pitch", "roll"]
            .iter()
            .zip(&mut rotation)
            .enumerate()
        {
            let n = number_at(&t, name, i + 1)?.unwrap_or(0.0);
            if !n.is_finite() {
                return Err(bad(
                    "rotation is { yaw, pitch, roll } in finite degrees".into()
                ));
            }
            *slot = (n % 360.0) as f32;
        }
    }
    let number = |k: &str, default: f64, max: f64| match spec.raw_get::<Option<f64>>(k)? {
        None => Ok(default as f32),
        Some(n) if (0.0..=max).contains(&n) => Ok(n as f32),
        Some(n) => Err(bad(format!("{k} is 0 to {max}, not {n}"))),
    };
    Ok(Image {
        id: 0,
        picture: super::image::picture(&spec.raw_get("image")?, what)?,
        pos: point(spec.raw_get("pos")?, "pos", what)?,
        size: size(spec.raw_get("size")?)?,
        rotation,
        full_bright: match spec.raw_get::<Option<String>>("light")?.as_deref() {
            None | Some("world") => false,
            Some("full") => true,
            Some(other) => return Err(bad(format!("light is `world` or `full`, not `{other}`"))),
        },
        alpha: number("alpha", 1.0, 1.0)?,
        range: number("range", IMAGE_RANGE, 1024.0)?,
    })
}

fn add(ctx: &Ctx, what: &str, mut node: Item) -> mlua::Result<Handle> {
    let (k, _) = ctx.caller(what)?;
    let mut s = store();
    let count = s.count(k);
    if *count as usize >= PER_MODULE {
        return Err(Error::runtime(format!(
            "{what}: more than {PER_MODULE} nodes in one module"
        )));
    }
    *count += 1;
    s.next += 1;
    let id = s.next;
    if let Item::Image(image) = &mut node {
        image.id = id;
    }
    s.entries.push(Entry {
        id,
        owner: k,
        node: Some(node),
    });
    s.dirty = true;
    Ok(Handle(id))
}

pub(super) fn table(lua: &Lua, ctx: &Arc<Ctx>) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.raw_set(
        "box",
        game_fn(lua, ctx, "torch.render.box", |_, ctx, spec: Table| {
            let what = "torch.render.box";
            add(ctx, what, Item::Node(read(&spec, None, what)?))
        })?,
    )?;
    t.raw_set(
        "line",
        game_fn(lua, ctx, "torch.render.line", |_, ctx, spec: Table| {
            let what = "torch.render.line";
            let from = point(spec.raw_get("from")?, "from", what)?;
            let to = point(spec.raw_get("to")?, "to", what)?;
            let base = Node {
                shape: Shape::Line {
                    from,
                    to,
                    width: LINE_WIDTH,
                },
                argb: 0xFFFF_FFFF,
                outline: false,
                through: false,
            };
            add(ctx, what, Item::Node(read(&spec, Some(base), what)?))
        })?,
    )?;
    t.raw_set(
        "label",
        game_fn(lua, ctx, "torch.render.label", |_, ctx, spec: Table| {
            let what = "torch.render.label";
            add(ctx, what, Item::Label(read_label(&spec, None, what)?))
        })?,
    )?;
    t.raw_set(
        "image",
        game_fn(lua, ctx, "torch.render.image", |_, ctx, spec: Table| {
            let what = "torch.render.image";
            let image = read_image(&spec, what)?;
            if !image.picture.alive() {
                return Ok((None, Some("the picture was removed".to_string())));
            }
            let (k, _) = ctx.caller(what)?;
            let held = store()
                .entries
                .iter()
                .filter(|e| e.owner == k && matches!(e.node, Some(Item::Image(_))))
                .count();
            if held >= IMAGES_PER_MODULE {
                return Ok((
                    None,
                    Some(format!(
                        "more than {IMAGES_PER_MODULE} images in one module"
                    )),
                ));
            }
            Ok((Some(add(ctx, what, Item::Image(image))?), None))
        })?,
    )?;
    t.raw_set("capture", super::capture::function(lua, ctx)?)?;
    t.raw_set(
        "clear",
        game_fn(lua, ctx, "torch.render.clear", |_, ctx, ()| {
            let (k, _) = ctx.caller("torch.render.clear")?;
            drop_owner(k);
            Ok(())
        })?,
    )?;
    t.set_readonly(true);
    Ok(t)
}
