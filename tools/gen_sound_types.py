#!/usr/bin/env python3

import argparse
import json
import re
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

_ap = argparse.ArgumentParser(description="Generate src/blocks/sound_types.rs.")
_ap.add_argument("--version", default="26.4",
                 help="reference/minecraft-<version> tree to read (default 26.4)")
_args = _ap.parse_args()
MC = ROOT / "reference" / f"minecraft-{_args.version}" / "net/minecraft"
DATA = ROOT / "reference" / f"minecraft-{_args.version}" / "data/minecraft/block_sound_set"
BLOCK = MC / "world/level/block"
PROPERTIES = BLOCK / "state/properties"
SOUNDS = BLOCK / "sounds"
KINDS = ROOT / "vendor/azalea/azalea-registry/src/builtin.rs"
OUT = ROOT / "src/blocks/sound_types.rs"

# `BlockBehaviour.Properties.blockSoundSet` defaults to STONE in 26.4, so a
# block with no `.sound(...)` (and no copying helper) sounds like stone.
DEFAULT = "STONE"
# Row 0: no set at all (`Properties.noSound()`, like `BlockSoundSet.EMPTY`).
NONE = "NONE"
COLORS = ("white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray",
          "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black")
WEATHER_PREFIXES = ("", "exposed_", "weathered_", "oxidized_", "waxed_", "waxed_exposed_",
                    "waxed_weathered_", "waxed_oxidized_")
# Constructors that call `properties.sound(type.blockSoundSet())` (or the
# hanging-sign variant) themselves, overriding the registration's properties:
# the block's set and toggle events come from the BlockSetType/WoodType.
SETTERS = {
    "DoorBlock": ("BlockSetType", "blockSoundSet", ("door_open", "door_close")),
    "TrapDoorBlock": ("BlockSetType", "blockSoundSet", ("trapdoor_open", "trapdoor_close")),
    "ButtonBlock": ("BlockSetType", "blockSoundSet", ("button_on", "button_off")),
    "BasePressurePlateBlock": ("BlockSetType", "blockSoundSet", ("plate_on", "plate_off")),
    "FenceGateBlock": ("WoodType", "blockSoundSet", ("gate_open", "gate_close")),
    "StandingSignBlock": ("WoodType", "blockSoundSet", None),
    "WallSignBlock": ("WoodType", "blockSoundSet", None),
    "CeilingHangingSignBlock": ("WoodType", "hangingSignSoundSet", None),
    "WallHangingSignBlock": ("WoodType", "hangingSignSoundSet", None),
}
# Record components from the sound set on (`skip` leading non-sound components:
# BlockSetType skips canOpenByHand/canOpenByWindCharge/
# canButtonBeActivatedByArrows/pressurePlateSensitivity, WoodType name/setType).
SET_FIELDS = ("blockSoundSet", "door_close", "door_open", "trapdoor_close", "trapdoor_open",
              "plate_off", "plate_on", "button_off", "button_on")
WOOD_FIELDS = ("blockSoundSet", "hangingSignSoundSet", "gate_close", "gate_open")
# JSON field -> row position (break, step, place, hit, fall).
SOUND_KEYS = ("break_sound", "step_sound", "place_sound", "hit_sound", "fall_sound")

def die(message):
    sys.exit("gen_sound_types: " + message)

def statements(body):
    out, depth, start = [], 0, 0
    for i, c in enumerate(body):
        if c in "({":
            depth += 1
        elif c in ")}":
            depth -= 1
        elif c == ";" and depth == 0:
            out.append(body[start:i].strip())
            start = i + 1
    return out

def args(text, open_paren):
    out, depth, start = [], 0, open_paren + 1
    for i in range(open_paren, len(text)):
        c = text[i]
        if c in "({":
            depth += 1
        elif c in ")}":
            depth -= 1
            if depth == 0:
                out.append(text[start:i].strip())
                return out
        elif c == "," and depth == 1:
            out.append(text[start:i].strip())
            start = i + 1
    die("unclosed call: " + text[:80])

def rust_float(value):
    return repr(float(value))

def sound_events():
    src = (MC / "sounds/SoundEvents.java").read_text()
    out = dict(re.findall(r"SoundEvent (\w+) = register\(\"([^\"]+)\"\)", src))
    for name, path in re.findall(
            r"Holder<SoundEvent> (\w+) = registerForHolder\(\"([^\"]+)\"\)", src):
        if name in out and out[name] != path:
            die("SoundEvents.%s registered twice with different paths" % name)
        out[name] = path
    return out

def sound_path(value, where):
    # A string "minecraft:block.ice.break", or an object {"sound_id": "..."}
    # (fire.json's break_sound). Absent is handled by the caller as "".
    if isinstance(value, dict):
        if set(value) - {"sound_id", "range"} or "sound_id" not in value:
            die("%s: unexpected sound object %s" % (where, value))
        value = value["sound_id"]
    if not isinstance(value, str):
        die("%s: unexpected sound value %r" % (where, value))
    return value.split(":", 1)[-1]

def block_sound_sets():
    # `BlockSoundSets.java` constants -> registry ids, one row per set.
    src = (SOUNDS / "BlockSoundSets.java").read_text()
    constants = re.findall(
        r"ResourceKey<BlockSoundSet> (\w+) = key\(\"([^\"]+)\"\)", src)
    if not constants:
        die("no BlockSoundSets constants found")
    names = [name for name, _ in constants]
    if len(names) != len(set(names)):
        die("duplicate BlockSoundSets constants")
    bootstrap = re.findall(r"context\.register\((\w+), new BlockSoundSet\(", src)
    if sorted(bootstrap) != sorted(names):
        die("BlockSoundSets bootstrap without a constant: %s"
            % (set(bootstrap) ^ set(names)))
    files = {p.stem: p for p in DATA.glob("*.json")}
    if {ident for _, ident in constants} != set(files):
        die("block_sound_set/*.json without a constant: %s"
            % (sorted(set(files) ^ {i for _, i in constants})))
    rows = {}
    for name, ident in constants:
        where = "minecraft:block_sound_set/" + ident
        data = json.loads(files[ident].read_text())
        unknown = set(data) - {"volume", "pitch"} - set(SOUND_KEYS)
        if unknown:
            die("%s: unknown keys %s" % (where, sorted(unknown)))
        events = [sound_path(data[k], where + ":" + k) if k in data else ""
                  for k in SOUND_KEYS]
        rows[name] = (rust_float(data.get("volume", 1.0)),
                      rust_float(data.get("pitch", 1.0)), events)
    return rows

def type_rows(cls, fields, skip):
    src = (PROPERTIES / (cls + ".java")).read_text()
    # A delegating constructor (`this(name, ...)`) supplies the defaults for
    # the short registrations; BlockSetType has none in 26.4.
    at = src.find("this(name")
    defaults = args(src, src.index("(", at)) if at >= 0 else None
    rows = {}
    for m in re.finditer(r"(\w+) = new %s\(" % cls, src):
        given = args(src, m.end() - 1)
        full = given if len(given) > 2 else defaults
        if full is None or len(full) - skip != len(fields):
            die("%s.%s: %d fields, expected %d"
                % (cls, m.group(1), len(full) - skip if full else 0, len(fields)))
        rows[m.group(1)] = dict(zip(fields, full[skip:]))
    return rows

def blocks_type_tables(events):
    def event(value):
        key = value.removeprefix("SoundEvents.")
        if key not in events:
            die("unknown event " + value)
        return events[key]

    def clean(rows):
        out = {}
        for name, row in rows.items():
            out[name] = {k: v.removeprefix("BlockSoundSets.") if k in
                         ("blockSoundSet", "hangingSignSoundSet") else event(v)
                         for k, v in row.items()}
        return out

    sets = clean(type_rows("BlockSetType", SET_FIELDS, 4))
    woods = clean(type_rows("WoodType", WOOD_FIELDS, 2))
    return {"BlockSetType": sets, "WoodType": woods}

def setter_of(cls, cache={}):
    if cls in SETTERS:
        return cls
    if cls not in cache:
        path = BLOCK / (cls + ".java")
        m = re.search(r"class %s(?:<[^{]*?>)? extends (\w+)" % cls,
                      path.read_text()) if path.exists() else None
        cache[cls] = setter_of(m.group(1)) if m else None
    return cache[cls]

def helpers(src):
    found = {}
    for m in re.finditer(r"(?:private|public) static [\w.<>?]+ (\w+)\(([^)]*)\) \{", src):
        depth, i = 1, m.end()
        while depth:
            depth += {"{": 1, "}": -1}.get(src[i], 0)
            i += 1
        body = src[m.end():i]
        if "BlockBehaviour.Properties.of" not in body:
            continue
        if "Copy(" in body:
            continue
        sounds = re.findall(r"\.sound\(\s*(?:BlockSoundSets\.)?(\w+)\)", body)
        params = [p.split()[-1] for p in m.group(2).split(",") if p.strip()]
        if sounds and sounds[-1] in params:
            found[m.group(1)] = params.index(sounds[-1])
        elif sounds:
            found[m.group(1)] = sounds[-1]
        elif ".noSound()" in body:
            found[m.group(1)] = NONE
        else:
            found[m.group(1)] = None
    return found

def block_statements(src):
    # Every registration is a top-level field in 26.4 (the trailing static
    # block only dumps state); scan to the `;` at depth 0, across lines.
    out = []
    for m in re.finditer(
            r"public static final (?:Block|ColorCollection<Block>|"
            r"WeatheringCopperCollection<Block>) (\w+) = ", src):
        depth, in_str, in_char, esc = 0, False, False, False
        for i in range(m.start(1), len(src)):
            c = src[i]
            if in_str or in_char:
                if esc:
                    esc = False
                elif c == "\\":
                    esc = True
                elif in_str and c == '"':
                    in_str = False
                elif in_char and c == "'":
                    in_char = False
                continue
            if c == '"':
                in_str = True
            elif c == "'":
                in_char = True
            elif c in "({":
                depth += 1
            elif c in ")}":
                depth -= 1
            elif c == ";" and depth == 0:
                out.append(" ".join(src[m.start(1):i].split()))
                break
        else:
            die("unterminated statement for " + m.group(1))
    static_at = src.find("   static {")
    if static_at >= 0:
        static = src[static_at:]
        for st in statements(static[static.index("{") + 1:]):
            if re.match(r"\w+ = ", st):
                out.append(" ".join(st.split()))
    return out

def resolve(src, types, tables):
    ids, colors, copper = {}, {}, {}
    for holder in ("BlockIds", "BlockItemIds"):
        ref = (MC / "references" / (holder + ".java")).read_text()
        for const, name in re.findall(
                r"\b([A-Z][A-Z0-9_]*) = (?:BlockItemId\.)?create\(\"([a-z0-9_]+)\"", ref):
            ids[holder + "." + const] = name
        for const, base in re.findall(r"\b([A-Z][A-Z0-9_]*) = createSimpleColored\(\"(\w+)\"\)", ref):
            colors[holder + "." + const] = base
        for const, base in re.findall(r"\b([A-Z][A-Z0-9_]*) = createSimpleCopper\(\"(\w+)\"\)", ref):
            copper[holder + "." + const] = [base] * 4
        special = re.search(r"COPPER_BLOCK_SPECIAL_NAMES = new WeatheringCopperCollection\.ByState<[^>]*>"
                            r"\(\s*\"(\w+)\",\s*\"(\w+)\",\s*\"(\w+)\",\s*\"(\w+)\"", ref)
        if special:
            copper[holder + ".COPPER_BLOCK"] = list(special.groups())
    helper = helpers(src)
    by_const, names_of, sound, pairs, rule = {}, {}, {}, {}, Counter()
    registered = 0

    def add(const, name, value, how):
        if value not in types:
            die("%s resolved to unknown BlockSoundSets.%s" % (name, value))
        if name in sound:
            die("registered twice: " + name)
        sound[name] = value
        by_const.setdefault(const, value)
        rule[how] += 1

    for st in block_statements(src):
        zipped = re.match(r"(\w+) = ColorCollection\.zipMap\(\s*ColorCollection\.VALUES, "
                          r"((?:BlockIds|BlockItemIds)\.\w+), \(color, id\) -> "
                          r"(?:\{\s*return\s*)?register(?:Legacy)?(?:Stair|Slab|Wall)\(\s*id, "
                          r"(?:\(Block\))?(\w+)\.pick\(color\)\)", st)
        if zipped:
            const, ref, base = zipped.groups()
            if ref not in colors:
                die("no colour collection for " + ref)
            if base not in names_of:
                die("%s copies %s, not yet resolved" % (const, base))
            names = [c + "_" + colors[ref] for c in COLORS]
            registered += len(names)
            names_of[const] = names
            for name, source in zip(names, names_of[base]):
                add(const, name, sound[source], "copy")
            continue
        m = re.match(r"(\w+) = ([\w.]+)\(\s*(?:(?:BlockIds|BlockItemIds)\.\w+)", st)
        if not m:
            if re.match(r"[A-Z_0-9]+ = ", st):
                die("unparsed statement: " + st[:100])
            continue
        const = m.group(1)
        ref = re.match(r"\w+ = [\w.]+\(\s*((?:BlockIds|BlockItemIds)\.\w+)", st).group(1)
        if m.group(2) == "ColorCollection.registerBlocks":
            if ref not in colors:
                die("no colour collection for " + ref)
            names = [c + "_" + colors[ref] for c in COLORS]
        elif m.group(2) == "WeatheringCopperCollection.registerBlocks":
            if ref not in copper:
                die("no copper collection for " + ref)
            names = [pre + ref_name for pre, ref_name in zip(
                WEATHER_PREFIXES, copper[ref] * 2)]
        else:
            if ref not in ids:
                die("no block id for " + ref)
            names = [ids[ref]]
        registered += len(names)
        names_of[const] = names

        classes = re.findall(r"new (\w+Block\w*)\(", st) + re.findall(r"(\w+Block\w*)::new", st)
        setters = {setter_of(c) for c in classes} - {None}
        if len(setters) > 1:
            die("two setter classes in " + const)
        if setters:
            setter = setters.pop()
            cls, field, events = SETTERS[setter]
            found = set(re.findall(r"\b(BlockSetType|WoodType)\.(\w+)", st))
            if len(found) != 1 or next(iter(found))[0] != cls:
                die("%s: %s needs one %s, found %s" % (const, setter, cls, found))
            row = tables[cls][next(iter(found))[1]]
            for name in names:
                add(const, name, row[field], "constructor")
                if events:
                    pairs[name] = (row[events[0]], row[events[1]])
            continue

        direct = [(x.start(), x.group(1)) for x in
                  re.finditer(r"\.sound\(\s*BlockSoundSets\.(\w+)\)", st)]
        silent = [x.start() for x in re.finditer(r"\.noSound\(\s*\)", st)]
        if st.count(".sound(") != len(direct):
            die("non-constant .sound in " + const)
        if direct or silent:
            # The last of `.sound(...)`/`.noSound()` wins, as in Properties.
            if silent and (not direct or silent[-1] > direct[-1][0]):
                for name in names:
                    add(const, name, NONE, "noSound")
            else:
                for name in names:
                    add(const, name, direct[-1][1], "direct")
            continue

        used = [h for h in helper if re.search(r"\b%s\(" % h, st)]
        if len(used) > 1:
            die("two helpers in %s: %s" % (const, used))
        if used:
            value = helper[used[0]]
            if isinstance(value, int):
                call_at = re.search(r"\b%s\(" % used[0], st).end() - 1
                arg = args(st, call_at)[value]
                if not arg.startswith("BlockSoundSets."):
                    die("%s: helper argument %s" % (const, arg))
                for name in names:
                    add(const, name, arg.removeprefix("BlockSoundSets."), "helper argument")
            elif value:
                for name in names:
                    add(const, name, value, "helper constant")
            else:
                for name in names:
                    add(const, name, DEFAULT, "default")
            continue

        copies = re.findall(r"Properties\.of(?:Full|Legacy)Copy\(\s*(?:\(BlockBehaviour\))?([\w.]+?)"
                            r"(?:\.weathering\(\)\.pick\(\s*\w+\))?\)", st)
        wall = re.search(r"wallVariant\(\s*(\w+)", st)
        stair = re.match(r"\w+ = register(?:Legacy)?(?:Stair|Slab|Wall)\(\s*[\w.]+, (\w+)\)", st)
        if ("Copy(" in st or wall or stair) and not (copies or wall or stair):
            die("unreadable copy in " + const)
        source = copies[0] if copies else wall.group(1) if wall else stair.group(1) if stair else None
        if source:
            source = source.removeprefix("Blocks.")
            if source not in by_const:
                die("%s copies %s, not yet resolved" % (const, source))
            for name in names:
                add(const, name, by_const[source], "copy")
            continue

        for name in names:
            add(const, name, DEFAULT, "default")

    # `DecoratedPotBlock.getSounds` overrides the (soundless) registration:
    # cracked pots use their own set, handled in `of()` below.
    if sound.get("decorated_pot") != "DECORATED_POT":
        if sound.get("decorated_pot") == DEFAULT:
            rule["default"] -= 1
        rule["override"] += 1
        sound["decorated_pot"] = "DECORATED_POT"
    return sound, pairs, rule, registered

def block_kinds():
    src = KINDS.read_text()
    start = src.index("enum BlockKind {")
    body = src[start:src.index("\n}", start)]
    return re.findall(r"^\s+(\w+) => \"([a-z0-9_]+)\",$", body, re.M)

HEADER = '''\
//! Generated by `tools/gen_sound_types.py` from the 26.4 `block_sound_set`
//! registry (`BlockSoundSets.java` and `data/minecraft/block_sound_set/*.json`),
//! Blocks.java, BlockSetType.java and WoodType.java. Do not edit by hand.
//!
//! `BlockState.getSounds` as a table, through `BlockState.as_block_kind`.
//! Row 0 is the empty set (`noSound()`); an empty event string ("") means the
//! set defines no such sound. Consumers must treat "" as silent.

use azalea::block::BlockState;
use azalea::block::properties::Cracked;
use azalea_registry::builtin::BlockKind;

/// A `block_sound_set` row, with the sound event names without namespace.
/// A field is "" when the set has no sound for it (or the block is silent).
pub struct SoundType {
    pub volume: f32,
    pub pitch: f32,
    pub break_event: &'static str,
    pub step_event: &'static str,
    pub place_event: &'static str,
    pub hit_event: &'static str,
    pub fall_event: &'static str,
}

/// The two events of a door, trapdoor or fence gate (`on` opens, `off` closes),
/// a button or a pressure plate (click on, click off). From `BlockSetType`, and
/// from `WoodType` for a fence gate.
pub struct BlockSetSounds {
    pub on: &'static str,
    pub off: &'static str,
}

/// `BlockState.getSounds`.
pub fn of(state: BlockState) -> &'static SoundType {
    let kind = state.as_block_kind();
    // `DecoratedPotBlock.getSounds`, the only per-state override.
    if kind == BlockKind::DecoratedPot && state.property::<Cracked>() == Some(true) {
        return &TYPES[DECORATED_POT_CRACKED];
    }
    &TYPES[BY_KIND[kind as usize] as usize]
}

/// The toggle events of `state`, or `None` for a block without any.
pub fn block_set(state: BlockState) -> Option<&'static BlockSetSounds> {
    SETS.get(SET_BY_KIND[state.as_block_kind() as usize] as usize)
}

'''

def main():
    sets = block_sound_sets()
    events = sound_events()
    tables = blocks_type_tables(events)
    sound, pairs, rule, registered = resolve(
        (BLOCK / "Blocks.java").read_text(), set(sets) | {NONE}, tables)

    kinds = block_kinds()
    names = [n for _, n in kinds]
    if set(names) != set(sound):
        die("BlockKind without a row: %s\nrow without a BlockKind: %s"
            % (sorted(set(names) - set(sound)), sorted(set(sound) - set(names))))
    if len(names) != registered or len(names) != len(set(names)):
        die("%d kinds, %d registrations" % (len(names), registered))

    order = [NONE] + list(sets)
    if len(order) > 255:
        die("sound set index no longer fits u8")
    sets_list = sorted(set(pairs.values()))
    if len(sets_list) >= 255:
        die("set index no longer fits u8")

    lines = [HEADER]
    lines.append("const DECORATED_POT_CRACKED: usize = %d;\n" % order.index("DECORATED_POT_CRACKED"))
    lines.append("/// A row of [`SET_BY_KIND`] for a block outside [`SETS`].\nconst NONE: u8 = 255;\n\n")
    lines.append(
        "const _: () = assert!(BlockKind::is_valid_id(%d) && !BlockKind::is_valid_id(%d));\n\n"
        % (len(kinds) - 1, len(kinds)))

    lines.append("#[rustfmt::skip]\nstatic TYPES: [SoundType; %d] = [\n" % len(order))
    for name in order:
        if name == NONE:
            volume, pitch, e = "1.0", "1.0", [""] * 5
        else:
            volume, pitch, e = sets[name]
        lines.append("    // %s\n" % name)
        lines.append('    SoundType { volume: %s, pitch: %s, break_event: "%s", step_event: "%s", '
                     'place_event: "%s", hit_event: "%s", fall_event: "%s" },\n'
                     % (volume, pitch, *e))
    lines.append("];\n\n")

    lines.append("/// Index into [`TYPES`], in `BlockKind` order.\n")
    lines.append("#[rustfmt::skip]\nstatic BY_KIND: [u8; %d] = [\n" % len(kinds))
    for _, name in kinds:
        lines.append("    %d, // %s: %s\n" % (order.index(sound[name]), name, sound[name]))
    lines.append("];\n\n")

    lines.append("#[rustfmt::skip]\nstatic SETS: [BlockSetSounds; %d] = [\n" % len(sets_list))
    for on, off in sets_list:
        lines.append('    BlockSetSounds { on: "%s", off: "%s" },\n' % (on, off))
    lines.append("];\n\n")

    lines.append("/// Index into [`SETS`], in `BlockKind` order.\n")
    lines.append("#[rustfmt::skip]\nstatic SET_BY_KIND: [u8; %d] = [\n" % len(kinds))
    cells = [str(sets_list.index(pairs[n])) if n in pairs else "NONE" for _, n in kinds]
    for i in range(0, len(cells), 16):
        lines.append("    " + ", ".join(cells[i:i + 16]) + ",\n")
    lines.append("];\n\n")

    lines.append('''\
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_door_sounds_like_its_block_set() {
        let door = BlockState::from(BlockKind::CherryDoor);
        assert_eq!(of(door).break_event, "block.cherry_wood.break");
        assert_eq!(block_set(door).unwrap().on, "block.cherry_wood_door.open");
        assert!(block_set(BlockState::from(BlockKind::Stone)).is_none());
    }

    #[test]
    fn absent_events_are_empty_and_ice_sets_are_distinct() {
        assert_eq!(of(BlockState::from(BlockKind::Water)).break_event, "");
        assert_eq!(of(BlockState::from(BlockKind::BrittleIce)).break_event, "block.brittle_ice.break");
        assert_ne!(of(BlockState::from(BlockKind::Ice)).break_event,
                   of(BlockState::from(BlockKind::BlueIce)).break_event);
    }
}
''')
    OUT.write_text("".join(lines))

    for how, count in rule.most_common():
        print("%-16s %d" % (how, count), file=sys.stderr)
    print("%-16s %d, %d rows (%d sets + NONE), %d event pairs on %d blocks"
          % ("rows", len(kinds), len(order), len(sets), len(sets_list), len(pairs)), file=sys.stderr)

main()
