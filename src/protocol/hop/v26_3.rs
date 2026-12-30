use super::*;

pub(super) fn move_entity_pos(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    moved_entity(body, false)
}

pub(super) fn move_entity_pos_rot(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    moved_entity(body, true)
}

fn moved_entity(body: &[u8], rotation: bool) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    r.varint()?;
    let entity = r.slice_from(0);
    let delta = r.take(6)?;
    let rot = if rotation { r.take(2)? } else { &[] };
    let on_ground = r.u8()? != 0;
    if r.remaining() != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(body.len());
    out.extend_from_slice(entity);
    out.push(u8::from(on_ground));
    out.extend_from_slice(delta);
    out.extend_from_slice(rot);
    Some(out.into_boxed_slice())
}

pub(super) fn move_entity_rot(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    r.varint()?;
    let entity = r.slice_from(0);
    let rot = r.take(2)?;
    let on_ground = r.u8()?;
    if r.remaining() != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(body.len());
    out.extend_from_slice(entity);
    out.push(on_ground);
    out.extend_from_slice(rot);
    Some(out.into_boxed_slice())
}

pub(super) fn entity_position_sync(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    r.varint()?;
    let entity = r.slice_from(0);
    let position = r.take(24)?;
    r.take(24)?;
    let rotation = r.take(8)?;
    let on_ground = r.u8()?;
    if r.remaining() != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(body.len());
    out.extend_from_slice(entity);
    write_varint(&mut out, 0);
    out.extend_from_slice(position);
    out.extend_from_slice(rotation);
    out.push(on_ground);
    Some(out.into_boxed_slice())
}

pub(super) fn light_update(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    r.varint()?;
    r.varint()?;
    let mut out = Vec::with_capacity(body.len());
    out.extend_from_slice(r.slice_from(0));
    light_data(&mut r, &mut out)?;
    Some(out.into_boxed_slice())
}

pub(super) fn light_data(r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    for _ in 0..4 {
        bit_set(r, out)?;
    }
    out.extend_from_slice(r.rest());
    Some(())
}

fn bit_set(r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    let longs = r.count()?;
    let words = r.take(longs.checked_mul(8)?)?;
    let byte = |i: usize| words[i / 8 * 8 + (7 - i % 8)];
    let mut len = words.len();
    while len > 0 && byte(len - 1) == 0 {
        len -= 1;
    }
    write_varint(out, i32::try_from(len).ok()?);
    out.extend((0..len).map(byte));
    Some(())
}

const FILTER_PARTIALLY_FILTERED: i32 = 2;

pub(super) fn player_chat(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    r.varint()?;
    r.take(16)?;
    r.varint()?;
    if r.u8()? != 0 {
        r.take(256)?;
    }
    skip_string(&mut r)?;
    r.take(8 + 8)?;
    let seen = r.count()?;
    for _ in 0..seen {
        if r.varint()? == 0 {
            r.take(256)?;
        }
    }
    if r.u8()? != 0 {
        nbt_tag(&mut r, &mut Vec::new())?;
    }
    let mut out = Vec::with_capacity(body.len());
    out.extend_from_slice(r.slice_from(0));
    let mask = r.varint()?;
    write_varint(&mut out, mask);
    if mask == FILTER_PARTIALLY_FILTERED {
        bit_set(&mut r, &mut out)?;
    }
    out.extend_from_slice(r.rest());
    Some(out.into_boxed_slice())
}

pub(super) fn previous_game_type_at(r: &mut Reader) -> Option<usize> {
    r.varint()?;
    skip_string(r)?;
    r.take(8 + 1)?;
    let at = r.pos();
    r.take(1 + 2)?;
    if r.u8()? != 0 {
        skip_string(r)?;
        r.take(8)?;
    }
    r.varint()?;
    r.varint()?;
    Some(at)
}

fn with_previous_game_type(body: &[u8], at: usize) -> Option<Box<[u8]>> {
    let mut out = Box::<[u8]>::from(body);
    out[at] = match body[at] as i8 {
        n @ 0..=3 => n as u8 + 1,
        _ => 0,
    };
    Some(out)
}

pub(super) fn login_777(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    login_prefix(&mut r)?;
    let at = previous_game_type_at(&mut r)?;
    r.take(2)?;
    if r.remaining() != 0 {
        return None;
    }
    with_previous_game_type(body, at)
}

pub(super) fn respawn(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let at = previous_game_type_at(&mut r)?;
    r.u8()?;
    if r.remaining() != 0 {
        return None;
    }
    with_previous_game_type(body, at)
}

const ANIMATE_SWING_MAIN: u8 = 0;
const ANIMATE_WAKE_UP: u8 = 2;
const ANIMATE_SWING_OFF: u8 = 3;
const ANIMATE_CRIT: u8 = 4;
const ANIMATE_MAGIC_CRIT: u8 = 5;

const SWING_WHACK: i32 = 1;
const SWING_DEFAULT_TICKS: i32 = 6;

pub(super) fn animate(swing_animation: u32, body: &[u8]) -> Option<(Option<u32>, Box<[u8]>)> {
    let mut r = Reader::new(body);
    r.varint()?;
    let entity = r.slice_from(0);
    let action = r.u8()?;
    if r.remaining() != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(entity.len() + 3);
    out.extend_from_slice(entity);
    let renumbered = match action {
        ANIMATE_SWING_MAIN | ANIMATE_SWING_OFF => {
            write_varint(&mut out, i32::from(action == ANIMATE_SWING_OFF));
            write_varint(&mut out, SWING_WHACK);
            write_varint(&mut out, SWING_DEFAULT_TICKS);
            return Some((Some(swing_animation), out.into_boxed_slice()));
        }
        ANIMATE_WAKE_UP => 0,
        ANIMATE_CRIT => 1,
        ANIMATE_MAGIC_CRIT => 2,
        _ => return None,
    };
    out.push(renumbered);
    Some((None, out.into_boxed_slice()))
}

pub(super) fn commands(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let mut out = Vec::with_capacity(body.len());
    let mut probe = Vec::new();
    let nodes = copied_count(&mut r, &mut out)?;
    for _ in 0..nodes {
        let flags = r.u8()?;
        out.push(flags);
        let children = copied_count(&mut r, &mut out)?;
        for _ in 0..children {
            write_varint(&mut out, r.varint()?);
        }
        if flags & 0x08 != 0 {
            write_varint(&mut out, r.varint()?);
        }
        match flags & 0x03 {
            1 => identifier(&mut r, &mut out)?,
            2 => {
                identifier(&mut r, &mut out)?;
                let parser = match r.varint()? {
                    id @ 0..=54 => id,
                    55 => 58,
                    56 => 61,
                    _ => {
                        trail::fail(trail::Why::Shape("an argument type 26.2 does not have"));
                        return None;
                    }
                };
                write_varint(&mut out, parser);
                copy_payload(&mut r, &mut out, &mut probe, parser, |cursor| {
                    azalea_protocol::packets::game::c_commands::BrigadierParser::azalea_read(cursor)
                        .is_ok()
                })?;
                if flags & 0x10 != 0 {
                    identifier(&mut r, &mut out)?;
                }
            }
            _ => {}
        }
    }
    write_varint(&mut out, r.varint()?);
    (r.remaining() == 0).then(|| out.into_boxed_slice())
}

pub(super) fn map_color(ids: &Ids) -> Option<i32> {
    const MAP_COLOR_776: i32 = 45;
    if ids.wire == 776 {
        return Some(MAP_COLOR_776);
    }
    Remap::between(776, ids.wire)?.map(IdSpace::DataComponentType, MAP_COLOR_776)
}

pub(super) fn added_in_777(native: i32) -> bool {
    Remap::between(NATIVE.protocol, 776).is_some_and(|back| {
        (0..back.source_len(IdSpace::DataComponentType)).contains(&native)
            && back.map(IdSpace::DataComponentType, native).is_none()
    })
}

pub(super) fn copy_value<T: AzBuf>(
    kind: DataComponentKind,
    r: &mut Reader,
    out: &mut Vec<u8>,
) -> Option<()> {
    let (_, len) = decode::<T>(kind, r)?;
    out.extend_from_slice(r.take(len)?);
    Some(())
}

pub(super) fn instrument(ids: &Ids, way: Way, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    let holder = r.varint()?;
    write_varint(out, holder);
    if holder != 0 {
        return Some(());
    }
    sound_holder_way(ids, way, r, out)?;
    out.extend_from_slice(r.take(8)?);
    match way {
        Way::In => write_varint(out, 0),
        Way::Out => {
            r.varint()?;
        }
    }
    nbt_tag(r, out)
}

const CONSUME_TELEPORT_RANDOMLY: i32 = 3;
const CONSUME_PLAY_SOUND: i32 = 4;

pub(super) fn consume_effects(
    ids: &Ids,
    way: Way,
    r: &mut Reader,
    out: &mut Vec<u8>,
) -> Option<()> {
    let n = copied_count(r, out)?;
    for _ in 0..n {
        let framed = r.rest();
        let kind = r.varint()?;
        let prefix = framed.len() - r.remaining();
        write_varint(out, kind);
        match kind {
            CONSUME_TELEPORT_RANDOMLY => {
                out.extend_from_slice(r.take(4)?);
                match way {
                    Way::In => out.push(1),
                    Way::Out => {
                        r.u8()?;
                    }
                }
            }
            CONSUME_PLAY_SOUND => sound_holder_way(ids, way, r, out)?,
            _ => copy_measured(r, out, framed, prefix, |cursor| {
                azalea_inventory::item::consume_effect::ConsumeEffect::azalea_read(cursor).is_ok()
            })?,
        }
    }
    Some(())
}

pub(super) fn pot_decorations(
    ids: &Ids,
    way: Way,
    r: &mut Reader,
    out: &mut Vec<u8>,
) -> Option<()> {
    let brick = azalea_registry::builtin::ItemKind::Brick.to_u32() as i32;
    match way {
        Way::In => {
            let n = r.count()?;
            if n > 4 {
                trail::fail(trail::Why::Shape("more than four pot sides"));
                return None;
            }
            let mut sides = [None; 4];
            for side in sides.iter_mut().take(n) {
                let item = way.map(ids, IdSpace::Item, r.varint()?)?;
                *side = (item != brick).then_some(item);
            }
            for side in sides {
                match side {
                    Some(item) => {
                        out.push(1);
                        write_varint(out, item);
                        out.extend_from_slice(&[1, 0, 0]);
                    }
                    None => out.push(0),
                }
            }
        }
        Way::Out => {
            let (value, len) = decode::<azalea_inventory::components::PotDecorations>(
                DataComponentKind::PotDecorations,
                r,
            )?;
            r.take(len)?;
            write_varint(out, 4);
            for side in [&value.back, &value.left, &value.right, &value.front] {
                let native = side
                    .as_ref()
                    .map_or(brick, |stack| stack.kind().to_u32() as i32);
                write_varint(out, way.map(ids, IdSpace::Item, native)?);
            }
        }
    }
    Some(())
}

pub(super) fn trim_material(way: Way, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    let holder = r.varint()?;
    write_varint(out, holder);
    if holder != 0 {
        return Some(());
    }
    let len = r.count()?;
    let name = std::str::from_utf8(r.take(len)?).ok()?;
    match way {
        Way::In => {
            let overrides = r.count()?;
            for _ in 0..overrides {
                skip_string(r)?;
                skip_string(r)?;
            }
            const PREFIX: &str = "minecraft:trim/";
            write_varint(out, (PREFIX.len() + name.len()) as i32);
            out.extend_from_slice(PREFIX.as_bytes());
            out.extend_from_slice(name.as_bytes());
        }
        Way::Out => {
            let path = name.split_once(':').map_or(name, |(_, path)| path);
            let suffix = path.strip_prefix("trim/").unwrap_or(path);
            write_varint(out, suffix.len() as i32);
            out.extend_from_slice(suffix.as_bytes());
            write_varint(out, 0);
        }
    }
    nbt_tag(r, out)
}

pub(super) fn registry_data(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let len = r.count()?;
    if r.take(len)? != b"minecraft:trim_material".as_slice() {
        return Some(Box::from(body));
    }
    let mut cursor = std::io::Cursor::new(body);
    let mut packet = ClientboundRegistryData::azalea_read(&mut cursor).ok()?;
    for (_, data) in &mut packet.entries {
        let Some(simdnbt::owned::NbtTag::Compound(material)) = data else {
            continue;
        };
        material.remove("override_armor_assets");
        let Some(simdnbt::owned::NbtTag::String(suffix)) = material.remove("asset_name") else {
            continue;
        };
        material.insert("palette_id", format!("minecraft:trim/{}", suffix.to_str()));
    }
    let mut out = Vec::with_capacity(body.len());
    packet.azalea_write(&mut out).ok()?;
    Some(out.into_boxed_slice())
}

pub(super) fn accept_teleportation(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    r.varint()?;
    Some(Box::from(r.slice_from(0)))
}

pub(super) fn punch(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    body.is_empty().then(|| Box::from([0u8]))
}

pub(crate) fn legacy_swing(off_hand: bool) -> Option<Box<[u8]>> {
    let id = PacketTable::for_protocol(crate::protocol::session())?.id(
        Phase::Game,
        Direction::Serverbound,
        "swing",
    )?;
    Some(frame(id, &[u8::from(off_hand)]))
}

const ACTION_CHANGE_DESTROY_DIRECTION: i32 = 1;

pub(super) fn player_action(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let action = r.varint()?;
    let action = match action {
        ACTION_CHANGE_DESTROY_DIRECTION => return Some(Box::default()),
        a if a > ACTION_CHANGE_DESTROY_DIRECTION => a - 1,
        a => a,
    };
    let mut out = Vec::with_capacity(body.len());
    write_varint(&mut out, action);
    out.extend_from_slice(r.rest());
    Some(out.into_boxed_slice())
}

pub(super) fn sign_update(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let pos = r.take(8)?;
    let lines_at = r.pos();
    for _ in 0..4 {
        skip_string(&mut r)?;
    }
    let lines = &body[lines_at..r.pos()];
    let slot = r.varint()?;
    if r.remaining() != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(body.len());
    out.extend_from_slice(pos);
    out.push(u8::from(slot == 1));
    out.extend_from_slice(lines);
    Some(out.into_boxed_slice())
}
