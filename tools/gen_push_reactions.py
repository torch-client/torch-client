#!/usr/bin/env python3

import argparse
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
_ap = argparse.ArgumentParser(description="Generate push_reactions.rs on stdout.")
_ap.add_argument("--version", default="26.4",
                 help="reference/minecraft-<version> tree to read (default 26.4)")
MC_DIR = Path("reference") / f"minecraft-{_ap.parse_args().version}" / "net/minecraft"
BLOCK = ROOT / MC_DIR / "world/level/block"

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

def helpers(src):
    found = {}
    for m in re.finditer(r"(?:private|public) static [\w.<>?]+ (\w+)\([^)]*\) \{", src):
        depth, i = 1, m.end()
        while depth:
            depth += {"{": 1, "}": -1}.get(src[i], 0)
            i += 1
        reaction = re.findall(r"pushReaction\(PushReaction\.(\w+)\)", src[m.end():i])
        if reaction:
            found[m.group(1)] = rust(reaction[-1])
    return found

RUST = {
    "PUSH_PULL": "Normal", "NORMAL": "Normal",
    "POPPED": "Destroy", "DESTROY": "Destroy",
    "IMMOVEABLE": "Block", "BLOCK": "Block",
    "PUSH": "PushOnly", "PUSH_ONLY": "PushOnly",
}

def rust(java):
    if java not in RUST:
        sys.exit("gen_push_reactions: no client variant for PushReaction.%s" % java)
    return RUST[java]

COLORS = ("white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray",
          "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black")
WEATHER_PREFIXES = ("", "exposed_", "weathered_", "oxidized_", "waxed_", "waxed_exposed_",
                    "waxed_weathered_", "waxed_oxidized_")

def id_tables():
    ids, colors, copper = {}, {}, {}
    for holder in ("BlockIds", "BlockItemIds"):
        text = (ROOT / MC_DIR / "references" / (holder + ".java")).read_text()
        for const, name in re.findall(
                r"\b([A-Z][A-Z0-9_]*) = (?:BlockItemId\.)?create\(\"([a-z0-9_]+)\"", text):
            ids[holder + "." + const] = [name]
        for const, base in re.findall(r"\b([A-Z][A-Z0-9_]*) = createSimpleColored\(\"(\w+)\"\)", text):
            colors[holder + "." + const] = [c + "_" + base for c in COLORS]
        for const, base in re.findall(r"\b([A-Z][A-Z0-9_]*) = createSimpleCopper\(\"(\w+)\"\)", text):
            copper[holder + "." + const] = [p + base for p in WEATHER_PREFIXES]
        special = re.search(r"COPPER_BLOCK_SPECIAL_NAMES = new WeatheringCopperCollection\.ByState"
                            r"(?:<[^>]*>)?\s*\(\s*\"(\w+)\"\s*,\s*\"(\w+)\"\s*,\s*\"(\w+)\"\s*,\s*\"(\w+)\"\s*\)", text)
        if special:
            copper[holder + ".COPPER_BLOCK"] = [p + n for p, n in zip(WEATHER_PREFIXES, special.groups() * 2)]
    return ids, colors, copper

def main():
    src = (BLOCK / "Blocks.java").read_text()
    helper = helpers(src)
    # 26.4 declares blocks as `public static final` fields (older trees used
    # assignments in a static block). statements() can glue a field onto the
    # preceding method text, so search the chunk instead of matching it.
    body = src[src.index("{", src.index("class Blocks")) + 1:]
    ids, colors, copper = id_tables()
    names_of, reaction, ref_names = {}, {}, {}
    for st in statements(body):
        m = re.search(r"(?:public\s+static\s+final\s+[\w.<>?]+\s+)?(\w+)\s*=\s*([\w.]+)\(\s*((?:BlockIds|BlockItemIds)\.\w+)", st)
        if not m:
            continue
        const, call, ref = m.groups()
        if call == "ColorCollection.registerBlocks":
            names = colors[ref]
        elif call == "WeatheringCopperCollection.registerBlocks":
            names = copper[ref]
        else:
            names = ids[ref]
        names_of[const] = names
        ref_names[ref] = names
        direct = re.findall(r"pushReaction\(PushReaction\.(\w+)\)", st)
        copy = re.search(r"of(?:Full|Legacy)Copy\((?:\(BlockBehaviour\))?(\w+)(?:\.weathering\(\)\.pick\(\w+\))?\)", st)
        stair = re.search(r"register(?:Legacy)?(?:Stair|Slab|Wall)\(\s*(?:BlockIds|BlockItemIds)\.\w+\s*,\s*(\w+)", st)
        wall = re.search(r"wallVariant\(([A-Z][A-Z0-9_]*)", st)
        used = [h for h in helper if re.search(r"\b%s\(" % h, st)]
        if direct:
            r = rust(direct[-1])
        elif used:
            r = helper[used[0]]
        elif copy:
            r = reaction.get(copy.group(1), "Normal")
        elif wall:
            # 26.4's wallVariant is ofFullCopy(standingBlock), which copies
            # pushReaction; 26.3 built fresh Properties and repeated an
            # explicit .pushReaction(...) at each call site instead.
            r = reaction.get(wall.group(1), "Normal")
        elif stair:
            r = reaction.get(stair.group(1), "Normal")
        else:
            r = "Normal"
        reaction[const] = r

    bet = (BLOCK / "entity/BlockEntityTypes.java").read_text()
    # BlockEntityTypes registers valid blocks as Blocks.<field> in 26.4 (via
    # .asList()/Util helpers for collections); also accept the id hubs
    # BlockIds./BlockItemIds., whose constants map through ref_names.
    entity = set()
    for holder, c in re.findall(r"\b(Blocks|BlockIds|BlockItemIds)\.(\w+)", bet):
        names = names_of.get(c) if holder == "Blocks" else ref_names.get(holder + "." + c)
        if names is None:
            sys.exit("gen_push_reactions: BlockEntityTypes references unknown %s.%s" % (holder, c))
        entity.update(names)
    entity = sorted(entity)

    by = {}
    for const, r in reaction.items():
        if r != "Normal":
            by.setdefault(r, []).extend(names_of[const])

    w = sys.stdout.write
    w("//! Generated by `tools/gen_push_reactions.py` from Blocks.java and BlockEntityTypes.java.\n\n")
    w("use super::PushReaction;\n\n")
    w("/// `BlockBehaviour.getPistonPushReaction`, by block id.\n")
    w("pub(super) fn push_reaction(id: &str) -> PushReaction {\n    match id {\n")
    for r in sorted(by):
        names = sorted(by[r])
        w("        " + "\n        | ".join('"%s"' % n for n in names))
        w(" => PushReaction::%s,\n" % r)
    w("        _ => PushReaction::Normal,\n    }\n}\n\n")
    w("/// `BlockStateBase.hasBlockEntity`, by block id.\n")
    w("pub(super) fn has_block_entity(id: &str) -> bool {\n    matches!(\n        id,\n        ")
    w("\n            | ".join('"%s"' % n for n in entity))
    w("\n    )\n}\n")

main()
