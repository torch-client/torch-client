use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use azalea_protocol::packets::ConnectionProtocol;

use azalea_buf::AzBuf;
use azalea_protocol::packets::config::c_registry_data::ClientboundRegistryData;
use azalea_registry::Registry as _;
use azalea_registry::builtin::{DataComponentKind, EntityKind, ParticleKind};
use azalea_registry::data::Biome;
use azalea_registry::identifier::Identifier;
use azalea_world::palette::PalletedContainerKind;

use super::fields::{self, Fields, Run};
use super::packets::{Direction, PacketTable, Phase};
use super::remap::{IdSpace, Remap};
use super::version::NATIVE;
use super::wire::{Reader, varint_len, write_varint, write_varlong};

mod v26_3;

pub(crate) use v26_3::legacy_swing;
use v26_3::{
    accept_teleportation, added_in_777, animate, commands, consume_effects, copy_value,
    entity_position_sync, instrument, light_data, light_update, login_777, map_color,
    move_entity_pos, move_entity_pos_rot, move_entity_rot, player_action, player_chat,
    pot_decorations, previous_game_type_at, punch, registry_data, respawn, sign_update,
    trim_material,
};

const ACTION_INTERACT: i32 = 0;
const ACTION_ATTACK: i32 = 1;
const ACTION_INTERACT_AT: i32 = 2;

const INPUT_SHIFT: u8 = 32;

const CLIENT_COMMANDS_774: i32 = 2;

const EVENT_TNT_PRIME_WIRE: u8 = 10;
const EVENT_TNT_PRIME: u8 = 70;

pub(crate) struct Ids {
    to_native: &'static Remap,
    from_native: &'static Remap,
    wire: i32,
}

impl Ids {
    fn v774(&self) -> bool {
        self.wire == 774
    }
}

type Rewrite = fn(&Ids, &[u8]) -> Option<Box<[u8]>>;

struct HopSpec {
    protocol: i32,
    login: &'static [(&'static str, Rewrite)],
    configuration: &'static [(&'static str, Rewrite)],
    layout_in: &'static [(&'static str, Rewrite)],
    inbound: &'static [(&'static str, Rewrite)],
    outbound: &'static [(&'static str, &'static str, Rewrite)],
    layout_out: &'static [(&'static str, &'static str, Rewrite)],
}

const RENAMED: &[(&str, &str)] = &[("spectator_action", "spectate_entity")];

fn older_name(native: &str) -> Option<&'static str> {
    RENAMED
        .iter()
        .find(|(name, _)| *name == native)
        .map(|(_, older)| *older)
}

fn newer_name(wire: &str) -> Option<&'static str> {
    RENAMED
        .iter()
        .find(|(_, older)| *older == wire)
        .map(|(name, _)| *name)
}

const LOGIN_LAYOUT: &[(&str, Rewrite)] = &[("login_finished", login_finished)];

const CONFIGURATION: &[(&str, Rewrite)] = &[
    ("update_tags", update_tags),
    ("registry_data", registry_data),
];

const LAYOUT_IN: &[(&str, Rewrite)] = &[("login", login), ("set_player_team", set_player_team)];

const V774: HopSpec = HopSpec {
    protocol: 774,
    login: LOGIN_LAYOUT,
    configuration: CONFIGURATION,
    layout_in: &[
        ("login", login),
        ("set_player_team", set_player_team),
        ("set_time", set_time),
    ],
    inbound: V775.inbound,
    outbound: &[
        ("attack", "interact", attack),
        ("interact", "interact", interact_use),
        ("container_click", "container_click", container_click),
        (
            "set_creative_mode_slot",
            "set_creative_mode_slot",
            creative_slot,
        ),
    ],
    layout_out: &[
        ("spectator_action", "interact", spectate_774),
        ("client_command", "client_command", client_command_774),
    ],
};

const V775: HopSpec = HopSpec {
    protocol: 775,
    login: LOGIN_LAYOUT,
    configuration: CONFIGURATION,
    layout_in: LAYOUT_IN,
    inbound: &[
        ("level_chunk_with_light", level_chunk),
        ("block_update", block_update),
        ("section_blocks_update", section_blocks_update),
        ("block_entity_data", block_entity_data),
        ("set_entity_data", entity_data),
        ("container_set_content", container_set_content),
        ("container_set_slot", container_set_slot),
        ("set_cursor_item", set_cursor_item),
        ("set_player_inventory", set_player_inventory),
        ("set_equipment", set_equipment),
        ("add_entity", add_entity),
        ("update_attributes", update_attributes),
        ("block_event", block_event),
        ("award_stats", award_stats),
        ("level_event", level_event),
        ("level_particles", level_particles),
        ("explode", explode),
        ("sound", sound),
        ("sound_entity", sound),
        ("update_recipes", update_recipes),
        ("recipe_book_add", recipe_book_add),
        ("place_ghost_recipe", place_ghost_recipe),
        ("update_advancements", update_advancements),
        ("merchant_offers", merchant_offers),
        ("update_tags", update_tags),
    ],
    outbound: &[
        ("container_click", "container_click", container_click),
        (
            "set_creative_mode_slot",
            "set_creative_mode_slot",
            creative_slot,
        ),
    ],
    layout_out: &[("spectator_action", "spectate_entity", spectator_action)],
};

const V776: HopSpec = HopSpec {
    protocol: 776,
    login: &[],
    configuration: CONFIGURATION,
    layout_in: &[],
    inbound: V775.inbound,
    outbound: V775.outbound,
    layout_out: &[],
};

const LAYOUT_IN_777: &[(&str, Rewrite)] = &[
    ("move_entity_pos", move_entity_pos),
    ("move_entity_pos_rot", move_entity_pos_rot),
    ("move_entity_rot", move_entity_rot),
    ("entity_position_sync", entity_position_sync),
    ("light_update", light_update),
    ("player_chat", player_chat),
    ("login", login_777),
    ("respawn", respawn),
    ("commands", commands),
];

const LAYOUT_OUT_777: &[(&str, &str, Rewrite)] = &[
    (
        "accept_teleportation",
        "accept_teleportation",
        accept_teleportation,
    ),
    ("punch", "swing", punch),
    ("player_action", "player_action", player_action),
    ("sign_update", "sign_update", sign_update),
];

#[derive(Clone, Copy, Default)]
struct Stages {
    layout: Option<Rewrite>,
    layout_777: Option<Rewrite>,
    ids: Option<Rewrite>,
}

#[derive(Clone, Copy)]
struct Outbound {
    wire: Option<u32>,
    ids: Option<Rewrite>,
    layout_777: Option<Rewrite>,
    layout: Option<Rewrite>,
}

enum Rewritten {
    Untouched,
    Failed,
    Body(Box<[u8]>),
}

struct PhaseIn {
    ids: Box<[u32]>,
    rewrite: Box<[Option<Rewrite>]>,
}

struct Watched {
    add_entity: u32,
    remove_entities: u32,
    set_entity_data: u32,
    entity_event: u32,
    login: u32,
    animate: u32,
    swing_animation: u32,
    player_input: u32,
    registry_data: u32,
}

pub(crate) struct Hop {
    ids: Ids,
    wire: &'static PacketTable,
    native: &'static PacketTable,
    inbound_game: Box<[u32]>,
    outbound_game: Box<[Option<u32>]>,
    inbound_rewrite: Box<[Stages]>,
    outbound_rewrite: Box<[Option<Outbound>]>,
    login_in: PhaseIn,
    config_in: PhaseIn,
    watched: Watched,
    fields: &'static Fields,
    trace: bool,
}

impl Hop {
    pub(crate) fn v774() -> &'static Hop {
        static HOP: OnceLock<Hop> = OnceLock::new();
        HOP.get_or_init(|| Hop::build(&V774))
    }

    pub(crate) fn v775() -> &'static Hop {
        static HOP: OnceLock<Hop> = OnceLock::new();
        HOP.get_or_init(|| Hop::build(&V775))
    }

    pub(crate) fn v776() -> &'static Hop {
        static HOP: OnceLock<Hop> = OnceLock::new();
        HOP.get_or_init(|| Hop::build(&V776))
    }

    fn build(spec: &HopSpec) -> Hop {
        let old = PacketTable::for_protocol(spec.protocol)
            .unwrap_or_else(|| panic!("no packet table for {}", spec.protocol));
        let new = PacketTable::native();
        let id = |dir, name: &str| {
            new.id(Phase::Game, dir, name)
                .unwrap_or_else(|| panic!("{} has no game packet {name}", NATIVE.name))
        };
        let wire_id = |dir, name: &str| {
            old.id(Phase::Game, dir, name)
                .or_else(|| older_name(name).and_then(|older| old.id(Phase::Game, dir, older)))
        };

        let inbound_game = (0..old.count(Phase::Game, Direction::Clientbound))
            .map(|wire| {
                let name = old
                    .name_of(Phase::Game, Direction::Clientbound, wire as u32)
                    .expect("in range");
                match (
                    new.id(Phase::Game, Direction::Clientbound, name),
                    newer_name(name),
                ) {
                    (Some(native), _) => native,
                    (None, Some(newer)) => id(Direction::Clientbound, newer),
                    (None, None) => id(Direction::Clientbound, name),
                }
            })
            .collect();
        let outbound_game = (0..new.count(Phase::Game, Direction::Serverbound))
            .map(|native| {
                let name = new
                    .name_of(Phase::Game, Direction::Serverbound, native as u32)
                    .expect("in range");
                wire_id(Direction::Serverbound, name)
            })
            .collect();

        let mut inbound_rewrite: Box<[Stages]> =
            vec![Stages::default(); new.count(Phase::Game, Direction::Clientbound)]
                .into_boxed_slice();
        for &(name, rewrite) in spec.layout_in {
            let slot = &mut inbound_rewrite[id(Direction::Clientbound, name) as usize];
            assert!(
                slot.layout.replace(rewrite).is_none(),
                "{name} has two inbound layout rewrites"
            );
        }
        for &(name, rewrite) in LAYOUT_IN_777 {
            let slot = &mut inbound_rewrite[id(Direction::Clientbound, name) as usize];
            slot.layout_777 = Some(rewrite);
        }
        for &(name, rewrite) in spec.inbound {
            let slot = &mut inbound_rewrite[id(Direction::Clientbound, name) as usize];
            assert!(
                slot.ids.replace(rewrite).is_none(),
                "{name} is rewritten inbound twice"
            );
        }

        let mut outbound_rewrite: Box<[Option<Outbound>]> =
            vec![None; new.count(Phase::Game, Direction::Serverbound)].into_boxed_slice();
        for (list, stage) in [
            (spec.outbound, 0),
            (LAYOUT_OUT_777, 1),
            (spec.layout_out, 2),
        ] {
            for &(name, wire_name, rewrite) in list {
                let wire = old.id(Phase::Game, Direction::Serverbound, wire_name);
                let slot = outbound_rewrite[id(Direction::Serverbound, name) as usize]
                    .get_or_insert(Outbound {
                        wire,
                        ids: None,
                        layout_777: None,
                        layout: None,
                    });
                assert_eq!(slot.wire, wire, "{name} goes out under two names");
                let stage = match stage {
                    0 => &mut slot.ids,
                    1 => &mut slot.layout_777,
                    _ => &mut slot.layout,
                };
                assert!(
                    stage.replace(rewrite).is_none(),
                    "{name} is rewritten outbound twice"
                );
            }
        }

        let phase_in = |phase: Phase, list: &[(&str, Rewrite)]| {
            let ids = (0..old.count(phase, Direction::Clientbound))
                .map(|wire| {
                    let name = old
                        .name_of(phase, Direction::Clientbound, wire as u32)
                        .expect("in range");
                    new.id(phase, Direction::Clientbound, name)
                        .unwrap_or_else(|| panic!("{} has no {phase:?} packet {name}", NATIVE.name))
                })
                .collect();
            let mut rewrite: Box<[Option<Rewrite>]> =
                vec![None; new.count(phase, Direction::Clientbound)].into_boxed_slice();
            for &(name, r) in list {
                let native = new
                    .id(phase, Direction::Clientbound, name)
                    .unwrap_or_else(|| panic!("{} has no {phase:?} packet {name}", NATIVE.name));
                rewrite[native as usize] = Some(r);
            }
            PhaseIn { ids, rewrite }
        };
        let login_in = phase_in(Phase::Login, spec.login);
        let config_in = phase_in(Phase::Configuration, spec.configuration);
        for phase in [Phase::Login, Phase::Configuration] {
            assert_eq!(
                old.count(phase, Direction::Serverbound),
                new.count(phase, Direction::Serverbound),
                "{phase:?} serverbound moved"
            );
        }
        assert_eq!(
            old.id(
                Phase::Configuration,
                Direction::Clientbound,
                "registry_data"
            ),
            new.id(
                Phase::Configuration,
                Direction::Clientbound,
                "registry_data"
            ),
            "registry_data moved"
        );

        let watched = Watched {
            add_entity: id(Direction::Clientbound, "add_entity"),
            remove_entities: id(Direction::Clientbound, "remove_entities"),
            set_entity_data: id(Direction::Clientbound, "set_entity_data"),
            entity_event: id(Direction::Clientbound, "entity_event"),
            login: id(Direction::Clientbound, "login"),
            animate: id(Direction::Clientbound, "animate"),
            swing_animation: id(Direction::Clientbound, "swing_animation"),
            player_input: id(Direction::Serverbound, "player_input"),
            registry_data: new
                .id(
                    Phase::Configuration,
                    Direction::Clientbound,
                    "registry_data",
                )
                .unwrap_or_else(|| panic!("{} has no configuration registry_data", NATIVE.name)),
        };

        Hop {
            ids: Ids {
                to_native: Remap::to_native(spec.protocol)
                    .unwrap_or_else(|| panic!("no remap from {}", spec.protocol)),
                from_native: Remap::from_native(spec.protocol)
                    .unwrap_or_else(|| panic!("no remap to {}", spec.protocol)),
                wire: spec.protocol,
            },
            wire: old,
            native: new,
            inbound_game,
            outbound_game,
            inbound_rewrite,
            outbound_rewrite,
            login_in,
            config_in,
            watched,
            fields: Fields::for_wire(spec.protocol)
                .unwrap_or_else(|| panic!("no metadata table from {}", spec.protocol)),
            trace: crate::diag::debug_on("proto"),
        }
    }

    pub(crate) fn inbound(&self, phase: ConnectionProtocol, raw: Box<[u8]>) -> Box<[u8]> {
        match phase {
            ConnectionProtocol::Game => self.inbound_game(raw).0,
            ConnectionProtocol::Login => {
                self.inbound_phase(Phase::Login, &self.login_in, phase, raw)
            }
            ConnectionProtocol::Configuration => {
                self.inbound_phase(Phase::Configuration, &self.config_in, phase, raw)
            }
            _ => {
                if self.trace {
                    passed_through("in", phase, &raw);
                }
                raw
            }
        }
    }

    fn inbound_phase(
        &self,
        phase_key: Phase,
        table: &PhaseIn,
        phase: ConnectionProtocol,
        raw: Box<[u8]>,
    ) -> Box<[u8]> {
        let mut r = Reader::new(&raw);
        let Some(wire_id) = r.varint().and_then(|id| u32::try_from(id).ok()) else {
            return raw;
        };
        let Some(&id) = table.ids.get(wire_id as usize) else {
            if self.trace {
                passed_through("in", phase, &raw);
            }
            return raw;
        };
        let body = r.rest();
        let Some(rewrite) = table.rewrite.get(id as usize).copied().flatten() else {
            if self.trace {
                passed_through("in", phase, &raw);
            }
            return if id == wire_id { raw } else { frame(id, body) };
        };
        let name = self
            .native
            .name_of(phase_key, Direction::Clientbound, id)
            .unwrap_or("?");
        trail::reset();
        let Some(rewritten) = rewrite(&self.ids, body) else {
            crate::log_warn!(
                "proto",
                "{name}: could not translate the body; passed through as the wire sent it. {}",
                trail::report(body)
            );
            return frame(id, body);
        };
        if self.trace {
            crate::log_debug!("proto", "in {phase:?} {name}({id}) +body");
        }
        frame(id, &rewritten)
    }

    fn inbound_game(&self, raw: Box<[u8]>) -> (Box<[u8]>, bool) {
        let mut r = Reader::new(&raw);
        let Some(wire_id) = r.varint().and_then(|id| u32::try_from(id).ok()) else {
            return (raw, false);
        };
        let Some(&native_id) = self.inbound_game.get(wire_id as usize) else {
            return (raw, false);
        };
        let body = r.rest();

        if native_id == self.watched.animate {
            if let Some((id, body)) = animate(self.watched.swing_animation, body) {
                return (frame(id.unwrap_or(native_id), &body), false);
            }
        }

        let stages = self
            .inbound_rewrite
            .get(native_id as usize)
            .copied()
            .unwrap_or_default();
        let (rewritten, failed) = match self.stages(
            Direction::Clientbound,
            native_id,
            [stages.layout, stages.layout_777, stages.ids],
            body,
        ) {
            Rewritten::Body(body) => (Some(body), false),
            Rewritten::Untouched => (None, false),
            Rewritten::Failed => (None, true),
        };

        if self.trace {
            self.trace_frame(
                "in",
                Direction::Clientbound,
                wire_id,
                Some(native_id),
                rewritten.is_some(),
            );
        }
        let out = match rewritten {
            Some(body) => frame(native_id, &body),
            None if native_id != wire_id => frame(native_id, body),
            None => raw,
        };
        (out, failed)
    }

    fn stages(
        &self,
        dir: Direction,
        native_id: u32,
        stages: [Option<Rewrite>; 3],
        body: &[u8],
    ) -> Rewritten {
        let mut current: Option<Box<[u8]>> = None;
        for rewrite in stages.into_iter().flatten() {
            let input = current.as_deref().unwrap_or(body);
            trail::reset();
            match rewrite(&self.ids, input) {
                Some(out) => current = Some(out),
                None => {
                    let name = self
                        .native
                        .name_of(Phase::Game, dir, native_id)
                        .unwrap_or("?");
                    match dir {
                        Direction::Clientbound => crate::log_warn!(
                            "proto",
                            "{name}: could not translate the body; passed through as the wire sent it. {}",
                            trail::report(input)
                        ),
                        Direction::Serverbound => crate::log_warn!(
                            "proto",
                            "{name}: could not rewrite the body for the wire; the frame was dropped. {}",
                            trail::report(input)
                        ),
                    }
                    return Rewritten::Failed;
                }
            }
        }
        match current {
            Some(body) => Rewritten::Body(body),
            None => Rewritten::Untouched,
        }
    }

    pub(crate) fn outbound(&self, phase: ConnectionProtocol, raw: Box<[u8]>) -> Box<[u8]> {
        if phase != ConnectionProtocol::Game {
            if self.trace {
                passed_through("out", phase, &raw);
            }
            return raw;
        }
        let mut r = Reader::new(&raw);
        let Some(native_id) = r.varint().and_then(|id| u32::try_from(id).ok()) else {
            return raw;
        };
        let body = r.rest();

        if let Some(&Some(out)) = self.outbound_rewrite.get(native_id as usize) {
            let body = match self.stages(
                Direction::Serverbound,
                native_id,
                [out.ids, out.layout_777, out.layout],
                body,
            ) {
                Rewritten::Body(body) => Some(body),
                Rewritten::Untouched => Some(Box::from(body)),
                Rewritten::Failed => None,
            };
            let layout = out.layout.is_some() || out.layout_777.is_some();
            let body = body.filter(|body| !layout || !body.is_empty());
            if self.trace {
                self.trace_frame(
                    "out",
                    Direction::Serverbound,
                    native_id,
                    out.wire.filter(|_| body.is_some()),
                    body.is_some(),
                );
            }
            return match (body, out.wire) {
                (Some(body), Some(wire_id)) => frame(wire_id, &body),
                _ => Box::new([]),
            };
        }

        let wire_id = self
            .outbound_game
            .get(native_id as usize)
            .copied()
            .flatten();
        if self.trace {
            self.trace_frame("out", Direction::Serverbound, native_id, wire_id, false);
        }
        match wire_id {
            Some(wire_id) if wire_id != native_id => frame(wire_id, body),
            Some(_) => raw,
            None => Box::new([]),
        }
    }

    fn trace_frame(&self, way: &str, dir: Direction, from: u32, to: Option<u32>, body: bool) {
        let (from_table, to_table) = match dir {
            Direction::Clientbound => (self.wire, self.native),
            Direction::Serverbound => (self.native, self.wire),
        };
        let name = |table: &PacketTable, id: Option<u32>| match id {
            Some(id) => table
                .name_of(Phase::Game, dir, id)
                .map_or_else(|| format!("?{id}"), |name| format!("{name}({id})")),
            None => "suppressed".to_owned(),
        };
        crate::log_debug!(
            "proto",
            "{way} {} -> {}{}",
            name(from_table, Some(from)),
            name(to_table, to),
            if body { " +body" } else { "" }
        );
    }

    fn by_entity_type(
        &self,
        kinds: &mut Arc<HashMap<i32, i32>>,
        raw: Box<[u8]>,
        failed: bool,
    ) -> Box<[u8]> {
        let mut r = Reader::new(&raw);
        let Some(id) = r.varint().and_then(|id| u32::try_from(id).ok()) else {
            return raw;
        };
        let watched = &self.watched;
        if id == watched.add_entity {
            if let Some((entity, kind)) = spawned(&mut r) {
                let kinds = Arc::make_mut(kinds);
                if failed {
                    kinds.remove(&entity);
                } else {
                    kinds.insert(entity, kind);
                }
            }
        } else if id == watched.remove_entities {
            if let Some(n) = r.count() {
                let kinds = Arc::make_mut(kinds);
                for _ in 0..n {
                    let Some(entity) = r.varint() else {
                        break;
                    };
                    kinds.remove(&entity);
                }
            }
        } else if id == watched.login {
            Arc::make_mut(kinds).clear();
        } else if id == watched.set_entity_data && !failed {
            let head = r.pos();
            let fields: &'static Fields = self.fields;
            let runs = r
                .varint()
                .and_then(|entity| kinds.get(&entity).copied())
                .and_then(|kind| fields.runs(kind));
            if let Some(runs) = runs {
                if let Some(body) = shifted_metadata(&raw[head..], runs) {
                    return frame(id, &body);
                }
            }
        } else if id == watched.entity_event {
            let event_at = r.pos() + 4;
            let entity = r
                .take(4)
                .and_then(|b| <[u8; 4]>::try_from(b).ok())
                .map(i32::from_be_bytes);
            let tnt_minecart = EntityKind::TntMinecart.to_u32() as i32;
            if r.u8() == Some(EVENT_TNT_PRIME_WIRE)
                && r.remaining() == 0
                && entity.and_then(|entity| kinds.get(&entity).copied()) == Some(tnt_minecart)
            {
                let mut raw = raw;
                raw[event_at] = EVENT_TNT_PRIME;
                return raw;
            }
        }
        raw
    }
}

fn spawned(r: &mut Reader) -> Option<(i32, i32)> {
    let entity = r.varint()?;
    r.take(16)?;
    Some((entity, r.varint()?))
}

fn shifted_metadata(body: &[u8], runs: &[Run]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let mut out = Vec::with_capacity(body.len());
    write_varint(&mut out, r.varint()?);
    let mut probe = Vec::new();
    loop {
        let index = r.u8()?;
        if index == fields::END {
            out.push(index);
            return Some(out.into_boxed_slice());
        }
        out.push(fields::map(runs, index)?);
        let serializer = r.varint()?;
        write_varint(&mut out, serializer);
        copy_payload(&mut r, &mut out, &mut probe, serializer, |cursor| {
            azalea::entity::EntityDataValue::azalea_read(cursor).is_ok()
        })?;
    }
}

fn passed_through(way: &str, phase: ConnectionProtocol, raw: &[u8]) {
    let dir = if way == "in" {
        Direction::Clientbound
    } else {
        Direction::Serverbound
    };
    let id = Reader::new(raw).varint().unwrap_or(-1);
    let name = u32::try_from(id)
        .ok()
        .and_then(|id| PacketTable::native().name_of(phase.into(), dir, id))
        .unwrap_or("?");
    crate::log_debug!("proto", "{way} {phase:?} {name}({id}) passed through");
}

pub(crate) struct Translator {
    hop: &'static Hop,
    seen: Seen,
    order: Option<Arc<EntryOrder>>,
}

#[derive(Clone, Default)]
struct Seen {
    kinds: Arc<HashMap<i32, i32>>,
    sneaking: bool,
}

impl Seen {
    fn kind(&self, entity: i32) -> Option<i32> {
        self.kinds.get(&entity).copied()
    }
}

impl Translator {
    pub(crate) fn for_protocol(protocol: i32) -> Option<Self> {
        let hop = match protocol {
            774 => Hop::v774(),
            775 => Hop::v775(),
            776 => Hop::v776(),
            _ => return None,
        };
        Some(Self {
            hop,
            seen: Seen::default(),
            order: None,
        })
    }

    fn record_input(&mut self, raw: &[u8]) {
        let mut r = Reader::new(raw);
        if r.varint() != Some(self.hop.watched.player_input as i32) {
            return;
        }
        if let Some(flags) = r.u8() {
            self.seen.sneaking = flags & INPUT_SHIFT != 0;
        }
    }

    fn record_registry(&mut self, raw: &[u8]) {
        let mut r = Reader::new(raw);
        if r.varint() != Some(self.hop.watched.registry_data as i32) {
            return;
        }
        let mut cursor = std::io::Cursor::new(r.rest());
        let Ok(packet) = ClientboundRegistryData::azalea_read(&mut cursor) else {
            return;
        };
        if let Some(registry) = LazyRegistry::of(&packet.registry_id) {
            let order = Arc::make_mut(self.order.get_or_insert_with(Default::default));
            order.record(registry, &packet);
        }
    }
}

#[derive(Clone, Copy)]
enum LazyRegistry {
    Instrument,
    JukeboxSong,
    DamageType,
    TrimMaterial,
    ChickenVariant,
    ZombieNautilusVariant,
}

impl LazyRegistry {
    const ALL: [LazyRegistry; 6] = [
        Self::Instrument,
        Self::JukeboxSong,
        Self::DamageType,
        Self::TrimMaterial,
        Self::ChickenVariant,
        Self::ZombieNautilusVariant,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Instrument => "instrument",
            Self::JukeboxSong => "jukebox_song",
            Self::DamageType => "damage_type",
            Self::TrimMaterial => "trim_material",
            Self::ChickenVariant => "chicken_variant",
            Self::ZombieNautilusVariant => "zombie_nautilus_variant",
        }
    }

    fn of(registry: &Identifier) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|candidate| *registry == Identifier::new(candidate.name()))
    }

    fn inline_holder(self) -> bool {
        matches!(
            self,
            Self::Instrument | Self::JukeboxSong | Self::TrimMaterial
        )
    }
}

#[derive(Clone, Default)]
struct EntryOrder {
    ids: [HashMap<Identifier, u32>; 6],
}

impl EntryOrder {
    fn record(&mut self, registry: LazyRegistry, packet: &ClientboundRegistryData) {
        self.ids[registry as usize] = packet
            .entries
            .iter()
            .enumerate()
            .map(|(id, (key, _))| (key.clone(), id as u32))
            .collect();
    }

    fn id(&self, registry: LazyRegistry, key: &Identifier) -> Option<u32> {
        self.ids[registry as usize].get(key).copied()
    }
}

thread_local! {
    static ORDER: std::cell::RefCell<Option<Arc<EntryOrder>>> = const { std::cell::RefCell::new(None) };
}

struct OrderScope;

impl OrderScope {
    fn enter(order: &Option<Arc<EntryOrder>>) -> Option<Self> {
        let order = order.as_ref()?;
        ORDER.with(|slot| *slot.borrow_mut() = Some(order.clone()));
        Some(Self)
    }
}

impl Drop for OrderScope {
    fn drop(&mut self) {
        ORDER.with(|slot| *slot.borrow_mut() = None);
    }
}

thread_local! {
    static SEEN: std::cell::RefCell<Option<Seen>> = const { std::cell::RefCell::new(None) };
}

struct SeenScope;

impl SeenScope {
    fn enter(seen: &Seen) -> Self {
        SEEN.with(|slot| *slot.borrow_mut() = Some(seen.clone()));
        Self
    }
}

impl Drop for SeenScope {
    fn drop(&mut self) {
        SEEN.with(|slot| *slot.borrow_mut() = None);
    }
}

fn seen<T>(ask: impl FnOnce(&Seen) -> T) -> T {
    SEEN.with(|slot| match &*slot.borrow() {
        Some(seen) => ask(seen),
        None => ask(&Seen::default()),
    })
}

impl azalea::connection::PacketTranslator for Translator {
    fn inbound(&mut self, phase: ConnectionProtocol, raw: Box<[u8]>) -> Box<[u8]> {
        if phase == ConnectionProtocol::Configuration && self.hop.ids.v774() {
            self.record_registry(&raw);
        }
        if phase != ConnectionProtocol::Game {
            let _order = OrderScope::enter(&self.order);
            return self.hop.inbound(phase, raw);
        }
        let (frame, failed) = {
            let _order = OrderScope::enter(&self.order);
            self.hop.inbound_game(raw)
        };
        self.hop.by_entity_type(&mut self.seen.kinds, frame, failed)
    }

    fn outbound(&mut self, phase: ConnectionProtocol, raw: Box<[u8]>) -> Box<[u8]> {
        if phase == ConnectionProtocol::Game {
            self.record_input(&raw);
        }
        let _seen = SeenScope::enter(&self.seen);
        self.hop.outbound(phase, raw)
    }
}

mod trail {
    use std::cell::RefCell;
    use std::fmt::Write as _;

    use azalea_registry::builtin::DataComponentKind;

    use crate::protocol::remap::IdSpace;
    use crate::protocol::version::NATIVE;

    #[derive(Clone, Copy)]
    pub(super) enum Step {
        Stack {
            at: usize,
            item: i32,
            count: i32,
        },
        Component {
            at: usize,
            wire: i32,
            kind: Option<DataComponentKind>,
            len: usize,
        },
    }

    #[derive(Clone, Copy)]
    pub(super) enum Why {
        Unmapped {
            space: IdSpace,
            raw: i32,
            to_native: bool,
        },
        Decode(DataComponentKind),
        Shape(&'static str),
    }

    #[derive(Default)]
    struct Trail {
        steps: Vec<Step>,
        why: Option<Why>,
        detail: String,
        at: Option<usize>,
    }

    thread_local! {
        static TRAIL: RefCell<Trail> = RefCell::new(Trail::default());
    }

    pub(super) fn reset() {
        TRAIL.with(|t| {
            let mut t = t.borrow_mut();
            t.steps.clear();
            t.why = None;
            t.detail.clear();
            t.at = None;
        });
    }

    pub(super) fn step(step: Step) {
        TRAIL.with(|t| t.borrow_mut().steps.push(step));
    }

    pub(super) fn finished(len: usize) {
        TRAIL.with(|t| {
            if let Some(Step::Component { len: slot, .. }) = t.borrow_mut().steps.last_mut() {
                *slot = len;
            }
        });
    }

    pub(super) fn fail(why: Why) {
        TRAIL.with(|t| {
            let mut t = t.borrow_mut();
            if t.why.is_none() {
                t.why = Some(why);
            }
        });
    }

    pub(super) fn fail_decode(kind: DataComponentKind, error: &dyn std::fmt::Display) {
        TRAIL.with(|t| {
            let mut t = t.borrow_mut();
            if t.why.is_none() {
                t.why = Some(Why::Decode(kind));
                t.detail = error.to_string();
            }
        });
    }

    pub(super) fn stopped_at(pos: usize) {
        TRAIL.with(|t| {
            let mut t = t.borrow_mut();
            if t.at.is_none() {
                t.at = Some(pos);
            }
        });
    }

    pub(super) fn reason() -> String {
        TRAIL.with(|t| describe(&t.borrow()))
    }

    fn describe(t: &Trail) -> String {
        match t.why {
            Some(Why::Unmapped { space, raw, to_native: true }) => {
                format!("wire {space:?} id {raw} names nothing in {}", NATIVE.name)
            }
            Some(Why::Unmapped { space, raw, to_native: false }) => {
                format!("{} {space:?} id {raw} names nothing on the wire", NATIVE.name)
            }
            Some(Why::Decode(kind)) => format!("{kind:?} did not decode: {}", t.detail),
            Some(Why::Shape(what)) => what.to_owned(),
            None => {
                "the frame ended before the layout did (a read ran off the end, or a count was negative)"
                    .to_owned()
            }
        }
    }

    pub(super) fn report(body: &[u8]) -> String {
        TRAIL.with(|t| {
            let t = t.borrow();
            let mut s = describe(&t);
            let at = t.at.unwrap_or(body.len());
            let _ = write!(s, " at byte {at} of {}", body.len());

            let start = t
                .steps
                .iter()
                .rposition(|step| matches!(step, Step::Stack { .. }))
                .unwrap_or(0);
            let stacks_before = t.steps[..start]
                .iter()
                .filter(|step| matches!(step, Step::Stack { .. }))
                .count();
            let _ = write!(s, "; {stacks_before} stacks walked before this one; trail:");
            if t.steps.is_empty() {
                s.push_str(" (no stack reached)");
            }
            for step in &t.steps[start..] {
                match *step {
                    Step::Stack { at, item, count } => {
                        let _ = write!(s, " stack@{at}[item {item} x{count}]");
                    }
                    Step::Component {
                        at,
                        wire,
                        kind: Some(kind),
                        len: 0,
                    } => {
                        let _ = write!(s, " {kind:?}({wire})@{at}[unfinished]");
                    }
                    Step::Component {
                        at,
                        wire,
                        kind: Some(kind),
                        len,
                    } => {
                        let _ = write!(s, " {kind:?}({wire})@{at}[{len}b]");
                    }
                    Step::Component {
                        at,
                        wire,
                        kind: None,
                        ..
                    } => {
                        let _ = write!(s, " ?({wire})@{at}[unmapped]");
                    }
                }
            }

            let lo = at.saturating_sub(16).min(body.len());
            let hi = (at + 48).min(body.len());
            let _ = write!(s, "; bytes {lo}..{hi}:");
            for byte in &body[lo..hi] {
                let _ = write!(s, " {byte:02x}");
            }
            s
        })
    }
}

fn frame(id: u32, body: &[u8]) -> Box<[u8]> {
    let mut out = Vec::with_capacity(varint_len(id as i32) + body.len());
    write_varint(&mut out, id as i32);
    out.extend_from_slice(body);
    out.into_boxed_slice()
}

fn set_time(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let game_time = r.take(8)?;
    let day_time = r.u64()? as i64;
    let ticking = r.u8()? != 0;

    let mut out = Vec::with_capacity(24);
    out.extend_from_slice(game_time);
    write_varint(&mut out, 1);
    write_varint(&mut out, 0);
    write_varlong(&mut out, day_time);
    out.extend_from_slice(&0f32.to_be_bytes());
    out.extend_from_slice(&if ticking { 1f32 } else { 0f32 }.to_be_bytes());
    Some(out.into_boxed_slice())
}

fn interact(body: &[u8], attacking: bool) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let entity_id = r.varint()?;

    let mut out = Vec::with_capacity(20);
    write_varint(&mut out, entity_id);
    let secondary = if attacking {
        write_varint(&mut out, ACTION_ATTACK);
        seen(|seen| seen.sneaking)
    } else {
        let hand = r.varint()?;
        let location = lp_vec3(&mut r)?;
        if seen(|seen| seen.kind(entity_id)).is_some_and(interacts_at) && !name_tag_in(hand) {
            let at = location.to_vec3();
            write_varint(&mut out, ACTION_INTERACT_AT);
            for axis in [at.x, at.y, at.z] {
                out.extend_from_slice(&(axis as f32).to_be_bytes());
            }
        } else {
            write_varint(&mut out, ACTION_INTERACT);
        }
        write_varint(&mut out, hand);
        r.u8()? != 0
    };
    out.push(u8::from(secondary));
    Some(out.into_boxed_slice())
}

fn interacts_at(native_kind: i32) -> bool {
    native_kind == EntityKind::ArmorStand.to_u32() as i32
}

static NAME_TAG_IN_HAND: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];

pub(crate) fn note_held_name_tag(off_hand: bool, is_name_tag: bool) {
    NAME_TAG_IN_HAND[usize::from(off_hand)].store(is_name_tag, Ordering::Relaxed);
}

fn name_tag_in(hand: i32) -> bool {
    usize::try_from(hand)
        .ok()
        .and_then(|i| NAME_TAG_IN_HAND.get(i))
        .is_some_and(|slot| slot.load(Ordering::Relaxed))
}

fn attack(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    interact(body, true)
}

fn interact_use(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    interact(body, false)
}

fn login_finished(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    r.take(16)?;
    skip_string(&mut r)?;
    let properties = r.count()?;
    for _ in 0..properties {
        skip_string(&mut r)?;
        skip_string(&mut r)?;
        if r.u8()? != 0 {
            skip_string(&mut r)?;
        }
    }
    if r.remaining() == 16 {
        return Some(body.into());
    }
    if r.remaining() != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(body.len() + 16);
    out.extend_from_slice(body);
    out.extend_from_slice(&[0; 16]);
    Some(out.into_boxed_slice())
}

fn skip_string(r: &mut Reader) -> Option<()> {
    let len = r.count()?;
    r.take(len)?;
    Some(())
}

const ONLINE_MODE: u8 = 0;

fn login(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    login_prefix(&mut r)?;
    previous_game_type_at(&mut r)?;
    let spawn_info_end = r.pos();
    r.u8()?;
    if r.remaining() != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(body.len() + 1);
    out.extend_from_slice(&body[..spawn_info_end]);
    out.push(ONLINE_MODE);
    out.extend_from_slice(&body[spawn_info_end..]);
    Some(out.into_boxed_slice())
}

fn login_prefix(r: &mut Reader) -> Option<()> {
    r.take(4 + 1)?;
    let levels = r.count()?;
    for _ in 0..levels {
        skip_string(r)?;
    }
    for _ in 0..3 {
        r.varint()?;
    }
    r.take(3)?;
    Some(())
}

const TEAM_COLORS: i32 = 16;

fn set_player_team(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    skip_string(&mut r)?;
    let method = r.u8()?;
    let head = r.pos();
    if !matches!(method, 0 | 2) {
        return Some(body.into());
    }

    let mut display = Vec::new();
    nbt_tag(&mut r, &mut display)?;
    let options = r.u8()?;
    let visibility = r.varint()?;
    let collision = r.varint()?;
    let color = r.varint()?;
    let mut prefix_and_suffix = Vec::new();
    nbt_tag(&mut r, &mut prefix_and_suffix)?;
    nbt_tag(&mut r, &mut prefix_and_suffix)?;

    let mut out = Vec::with_capacity(body.len() + 2);
    out.extend_from_slice(&body[..head]);
    out.extend_from_slice(&display);
    out.extend_from_slice(&prefix_and_suffix);
    write_varint(&mut out, visibility);
    write_varint(&mut out, collision);
    if (0..TEAM_COLORS).contains(&color) {
        out.push(1);
        write_varint(&mut out, color);
    } else {
        out.push(0);
    }
    out.push(options);
    out.extend_from_slice(r.rest());
    Some(out.into_boxed_slice())
}

fn spectator_action(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut out = Vec::with_capacity(5);
    if let Some(target) = spectate_target(body)? {
        write_varint(&mut out, target);
    }
    Some(out.into_boxed_slice())
}

fn spectate_774(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    match spectate_target(body)? {
        Some(target) => {
            let mut attack = Vec::with_capacity(5);
            write_varint(&mut attack, target);
            interact(&attack, true)
        }
        None => Some(Box::default()),
    }
}

fn spectate_target(body: &[u8]) -> Option<Option<i32>> {
    let mut r = Reader::new(body);
    let target = r.varint()?;
    if r.remaining() != 0 {
        return None;
    }
    if target == 0 {
        return Some(None);
    }
    Some(Some(target.checked_sub(1)?))
}

fn client_command_774(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let action = Reader::new(body).varint()?;
    let out: Box<[u8]> = if (0..CLIENT_COMMANDS_774).contains(&action) {
        Box::from(body)
    } else {
        Box::default()
    };
    Some(out)
}

fn state(ids: &Ids, id: i32) -> Option<i32> {
    ids.to_native.map(IdSpace::BlockState, id)
}

fn block(ids: &Ids, id: i32) -> Option<i32> {
    ids.to_native.map(IdSpace::Block, id)
}

fn lp_vec3(r: &mut Reader) -> Option<azalea_core::delta::LpVec3> {
    let mut cursor = std::io::Cursor::new(r.rest());
    let value = azalea_core::delta::LpVec3::azalea_read(&mut cursor).ok()?;
    r.take(usize::try_from(cursor.position()).ok()?)?;
    Some(value)
}

fn copy_payload(
    r: &mut Reader,
    out: &mut Vec<u8>,
    probe: &mut Vec<u8>,
    native: i32,
    read: impl FnOnce(&mut std::io::Cursor<&[u8]>) -> bool,
) -> Option<()> {
    const ID_ROOM: usize = 5;
    if probe.is_empty() {
        probe.reserve(2 * ID_ROOM + r.remaining());
        probe.resize(ID_ROOM, 0);
        probe.extend_from_slice(r.rest());
    }
    let end = probe.len();
    let value = end - r.remaining();
    write_varint(probe, native);
    let prefix = probe.len() - end;
    probe.copy_within(end.., value - prefix);
    probe.truncate(end);
    copy_measured(r, out, &probe[value - prefix..], prefix, read)
}

fn copy_measured(
    r: &mut Reader,
    out: &mut Vec<u8>,
    framed: &[u8],
    prefix: usize,
    read: impl FnOnce(&mut std::io::Cursor<&[u8]>) -> bool,
) -> Option<()> {
    let mut cursor = std::io::Cursor::new(framed);
    if !read(&mut cursor) {
        return None;
    }
    let length = usize::try_from(cursor.position())
        .ok()?
        .checked_sub(prefix)?;
    out.extend_from_slice(r.take(length)?);
    Some(())
}

fn particle(ids: &Ids, r: &mut Reader, out: &mut Vec<u8>, probe: &mut Vec<u8>) -> Option<()> {
    let native = ids.to_native.map(IdSpace::ParticleType, r.varint()?)?;
    write_varint(out, native);

    match ParticleKind::from_u32(u32::try_from(native).ok()?)? {
        ParticleKind::Block
        | ParticleKind::BlockMarker
        | ParticleKind::FallingDust
        | ParticleKind::DustPillar
        | ParticleKind::BlockCrumble => {
            let id = state(ids, r.varint()?)?;
            write_varint(out, id);
        }
        ParticleKind::Item => stack_template(ids, r, out)?,
        _ => copy_payload(r, out, probe, native, |cursor| {
            azalea::entity::particle::Particle::azalea_read(cursor).is_ok()
        })?,
    }
    Some(())
}

fn sound_holder(ids: &Ids, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    sound_holder_way(ids, Way::In, r, out)
}

fn sound_holder_way(ids: &Ids, way: Way, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    let raw = r.varint()?;
    if raw == 0 {
        write_varint(out, 0);
        identifier(r, out)?;
        if flag(r, out)? {
            out.extend_from_slice(r.take(4)?);
        }
        return Some(());
    }
    let moved = way.map(ids, IdSpace::SoundEvent, raw.checked_sub(1)?)?;
    write_varint(out, moved + 1);
    Some(())
}

const SERIALIZER_ITEM_STACK: i32 = 7;
const SERIALIZER_BLOCK_STATE: i32 = 14;
const SERIALIZER_OPTIONAL_BLOCK_STATE: i32 = 15;
const SERIALIZER_PARTICLE: i32 = 16;
const SERIALIZER_PARTICLES: i32 = 17;

fn item_stack(ids: &Ids, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    let at = r.pos();
    let count = r.varint()?;
    write_varint(out, count);
    if count <= 0 {
        return Some(());
    }
    let raw = r.varint()?;
    trail::step(trail::Step::Stack {
        at,
        item: raw,
        count,
    });
    let walked = Way::In.map(ids, IdSpace::Item, raw).and_then(|item| {
        write_varint(out, item);
        patch(ids, Way::In, r, out)
    });
    if walked.is_none() {
        trail::stopped_at(r.pos());
    }
    walked
}

#[derive(Clone, Copy)]
enum Way {
    In,
    Out,
}

impl Way {
    fn map(self, ids: &Ids, space: IdSpace, raw: i32) -> Option<i32> {
        let to_native = matches!(self, Way::In);
        let remap = if to_native {
            ids.to_native
        } else {
            ids.from_native
        };
        let moved = remap.map(space, raw);
        if moved.is_none() {
            trail::fail(trail::Why::Unmapped {
                space,
                raw,
                to_native,
            });
        }
        moved
    }
}

fn patch(ids: &Ids, way: Way, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    let with_payload = r.count()?;
    let without = r.count()?;
    let counts = out.len();
    write_varint(out, with_payload as i32);
    write_varint(out, without as i32);

    let mut kept_with = 0;
    for _ in 0..with_payload {
        kept_with += i32::from(component(ids, way, r, out)?);
    }
    let mut kept_without = 0;
    for _ in 0..without {
        let raw = r.varint()?;
        if matches!(way, Way::In) && Some(raw) == map_color(ids) {
            continue;
        }
        if matches!(way, Way::Out) && added_in_777(raw) {
            continue;
        }
        write_varint(out, way.map(ids, IdSpace::DataComponentType, raw)?);
        kept_without += 1;
    }
    if (kept_with, kept_without) != (with_payload as i32, without as i32) {
        let mut both = Vec::with_capacity(10);
        write_varint(&mut both, kept_with);
        write_varint(&mut both, kept_without);
        let old = varint_len(with_payload as i32) + varint_len(without as i32);
        out.splice(counts..counts + old, both).for_each(drop);
    }
    Some(())
}

fn component(ids: &Ids, way: Way, r: &mut Reader, out: &mut Vec<u8>) -> Option<bool> {
    let at = r.pos();
    let raw = r.varint()?;
    if matches!(way, Way::In) && Some(raw) == map_color(ids) {
        r.take(4)?;
        return Some(false);
    }
    let moved = way.map(ids, IdSpace::DataComponentType, raw);
    let native = match way {
        Way::In => moved,
        Way::Out => Some(raw),
    };
    let kind = native.and_then(|id| DataComponentKind::from_u32(u32::try_from(id).ok()?));
    trail::step(trail::Step::Component {
        at,
        wire: raw,
        kind,
        len: 0,
    });
    let kind = kind?;
    let Some(moved) = moved else {
        if matches!(way, Way::Out) && added_in_777(raw) {
            let mark = out.len();
            payload(ids, way, kind, r, out)?;
            out.truncate(mark);
            return Some(false);
        }
        return None;
    };
    write_varint(out, moved);
    let walked = payload(ids, way, kind, r, out);
    match walked {
        Some(()) => trail::finished(r.pos() - at),
        None => trail::stopped_at(r.pos()),
    }
    walked.map(|()| true)
}

fn payload(
    ids: &Ids,
    way: Way,
    kind: DataComponentKind,
    r: &mut Reader,
    out: &mut Vec<u8>,
) -> Option<()> {
    if nested(ids, way, kind, r, out)? {
        return Some(());
    }
    let mut cursor = std::io::Cursor::new(r.rest());
    let mut value =
        match azalea_inventory::components::DataComponentUnion::azalea_read_as(kind, &mut cursor) {
            Ok(value) => value,
            Err(e) => {
                trail::fail_decode(kind, &e);
                return None;
            }
        };
    unsafe { value.drop_as(kind) };
    let length = usize::try_from(cursor.position()).ok()?;
    out.extend_from_slice(r.take(length)?);
    Some(())
}

fn nested(
    ids: &Ids,
    way: Way,
    kind: DataComponentKind,
    r: &mut Reader,
    out: &mut Vec<u8>,
) -> Option<bool> {
    let (list, optional) = match kind {
        DataComponentKind::Container => (true, true),
        DataComponentKind::BundleContents | DataComponentKind::ChargedProjectiles => (true, false),
        DataComponentKind::UseRemainder => (false, false),
        _ => return widened(ids, way, kind, r, out),
    };
    let n = if list { copied_count(r, out)? } else { 1 };
    for _ in 0..n {
        if !ids.v774() {
            if optional && !flag(r, out)? {
                continue;
            }
            write_varint(out, way.map(ids, IdSpace::Item, r.varint()?)?);
            write_varint(out, r.varint()?);
            patch(ids, way, r, out)?;
            continue;
        }
        match way {
            Way::In => {
                let count = r.varint()?;
                if count <= 0 {
                    if !optional {
                        trail::fail(trail::Why::Shape(
                            "an empty nested stack where 775 holds a template, which cannot be empty",
                        ));
                        return None;
                    }
                    out.push(0);
                    continue;
                }
                if optional {
                    out.push(1);
                }
                write_varint(out, way.map(ids, IdSpace::Item, r.varint()?)?);
                write_varint(out, count);
            }
            Way::Out => {
                if optional && r.u8()? == 0 {
                    write_varint(out, 0);
                    continue;
                }
                let item = way.map(ids, IdSpace::Item, r.varint()?)?;
                write_varint(out, r.varint()?);
                write_varint(out, item);
            }
        }
        patch(ids, way, r, out)?;
    }
    Some(true)
}

fn widened(
    ids: &Ids,
    way: Way,
    kind: DataComponentKind,
    r: &mut Reader,
    out: &mut Vec<u8>,
) -> Option<bool> {
    match kind {
        DataComponentKind::DamageResistant | DataComponentKind::ProvidesBannerPatterns => {
            tag_or_holder_set(ids, way, r, out)?;
        }
        DataComponentKind::BlocksAttacks => {
            out.extend_from_slice(r.take(8)?);
            let n = copied_count(r, out)?;
            for _ in 0..n {
                out.extend_from_slice(r.take(4)?);
                if flag(r, out)? {
                    copy_holder_set(r, out)?;
                }
                out.extend_from_slice(r.take(8)?);
            }
            out.extend_from_slice(r.take(12)?);
            if flag(r, out)? {
                tag_or_holder_set(ids, way, r, out)?;
            }
            for _ in 0..2 {
                if flag(r, out)? {
                    sound_holder_way(ids, way, r, out)?;
                }
            }
        }
        DataComponentKind::CanPlaceOn | DataComponentKind::CanBreak => {
            let n = copied_count(r, out)?;
            for _ in 0..n {
                block_predicate(ids, way, r, out)?;
            }
        }
        DataComponentKind::TooltipDisplay => {
            out.push(r.u8()?);
            let n = copied_count(r, out)?;
            for _ in 0..n {
                write_varint(out, way.map(ids, IdSpace::DataComponentType, r.varint()?)?);
            }
        }
        _ => return resound(ids, way, kind, r, out),
    }
    Some(true)
}

fn resound(
    ids: &Ids,
    way: Way,
    kind: DataComponentKind,
    r: &mut Reader,
    out: &mut Vec<u8>,
) -> Option<bool> {
    use azalea_inventory::components as c;
    match kind {
        DataComponentKind::Equippable => rewrite_value::<c::Equippable>(kind, r, out, |v| {
            sound_entry(ids, way, &mut v.equip_sound)?;
            sound_entry(ids, way, &mut v.shearing_sound)?;
            v.allowed_entities.as_mut().map_or(Some(()), |set| {
                holder_set(ids, way, IdSpace::EntityType, set)
            })
        })?,
        DataComponentKind::Tool => rewrite_value::<c::Tool>(kind, r, out, |v| {
            v.rules
                .iter_mut()
                .try_for_each(|rule| holder_set(ids, way, IdSpace::Block, &mut rule.blocks))
        })?,
        DataComponentKind::Instrument => {
            if lazy_reference(ids, way, LazyRegistry::Instrument, r, out)? {
                return Some(true);
            }
            instrument(ids, way, r, out)?
        }
        DataComponentKind::JukeboxPlayable => {
            if lazy_reference(ids, way, LazyRegistry::JukeboxSong, r, out)? {
                return Some(true);
            }
            rewrite_value::<c::JukeboxPlayable>(kind, r, out, |v| match &mut v.value {
                azalea_registry::Holder::Direct(inline) => {
                    sound_entry(ids, way, &mut inline.sound_event)
                }
                azalea_registry::Holder::Reference(_) => Some(()),
            })?
        }
        DataComponentKind::Consumable => {
            out.extend_from_slice(r.take(4)?);
            write_varint(out, r.varint()?);
            sound_holder_way(ids, way, r, out)?;
            flag(r, out)?;
            consume_effects(ids, way, r, out)?
        }
        DataComponentKind::DeathProtection => consume_effects(ids, way, r, out)?,
        DataComponentKind::BreakSound => {
            rewrite_value::<c::BreakSound>(kind, r, out, |v| sound_entry(ids, way, &mut v.sound))?
        }
        DataComponentKind::PiercingWeapon => {
            rewrite_value::<c::PiercingWeapon>(kind, r, out, |v| {
                v.sound
                    .as_mut()
                    .map_or(Some(()), |s| sound_entry(ids, way, s))?;
                v.hit_sound
                    .as_mut()
                    .map_or(Some(()), |s| sound_entry(ids, way, s))
            })?
        }
        DataComponentKind::KineticWeapon => rewrite_value::<c::KineticWeapon>(kind, r, out, |v| {
            v.sound
                .as_mut()
                .map_or(Some(()), |s| sound_entry(ids, way, s))?;
            v.hit_sound
                .as_mut()
                .map_or(Some(()), |s| sound_entry(ids, way, s))
        })?,
        DataComponentKind::Repairable => rewrite_value::<c::Repairable>(kind, r, out, |v| {
            holder_set(ids, way, IdSpace::Item, &mut v.items)
        })?,
        DataComponentKind::PotDecorations => pot_decorations(ids, way, r, out)?,
        DataComponentKind::Trim => {
            trim_material(way, r, out)?;
            copy_value::<
                azalea_registry::Holder<azalea_registry::data::TrimPattern, c::DirectTrimPattern>,
            >(kind, r, out)?
        }
        DataComponentKind::AttributeModifiers => {
            rewrite_value::<c::AttributeModifiers>(kind, r, out, |v| {
                v.modifiers.iter_mut().try_for_each(|entry| {
                    registry_entry(ids, way, IdSpace::Attribute, &mut entry.kind)
                })
            })?
        }
        DataComponentKind::EntityData => rewrite_value::<c::EntityData>(kind, r, out, |v| {
            registry_entry(ids, way, IdSpace::EntityType, &mut v.kind)
        })?,
        DataComponentKind::BlockEntityData => {
            rewrite_value::<c::BlockEntityData>(kind, r, out, |v| {
                registry_entry(ids, way, IdSpace::BlockEntityType, &mut v.kind)
            })?
        }
        DataComponentKind::Bees => rewrite_value::<c::Bees>(kind, r, out, |v| {
            v.occupants
                .iter_mut()
                .try_for_each(|bee| registry_entry(ids, way, IdSpace::EntityType, &mut bee.kind))
        })?,
        DataComponentKind::ProvidesTrimMaterial => {
            if !lazy_reference(ids, way, LazyRegistry::TrimMaterial, r, out)? {
                trim_material(way, r, out)?;
            }
        }
        DataComponentKind::DamageType
        | DataComponentKind::ChickenVariant
        | DataComponentKind::ZombieNautilusVariant => {
            let registry = match kind {
                DataComponentKind::DamageType => LazyRegistry::DamageType,
                DataComponentKind::ChickenVariant => LazyRegistry::ChickenVariant,
                _ => LazyRegistry::ZombieNautilusVariant,
            };
            return Some(lazy_reference(ids, way, registry, r, out)?);
        }
        _ => return Some(false),
    }
    Some(true)
}

fn rewrite_value<T: AzBuf>(
    kind: DataComponentKind,
    r: &mut Reader,
    out: &mut Vec<u8>,
    edit: impl FnOnce(&mut T) -> Option<()>,
) -> Option<()> {
    let (mut value, len) = decode::<T>(kind, r)?;
    edit(&mut value)?;
    value.azalea_write(out).ok()?;
    r.take(len)?;
    Some(())
}

fn decode<T: AzBuf>(kind: DataComponentKind, r: &Reader) -> Option<(T, usize)> {
    let mut cursor = std::io::Cursor::new(r.rest());
    match T::azalea_read(&mut cursor) {
        Ok(value) => Some((value, usize::try_from(cursor.position()).ok()?)),
        Err(e) => {
            trail::fail_decode(kind, &e);
            None
        }
    }
}

fn registry_entry<R: azalea_registry::Registry>(
    ids: &Ids,
    way: Way,
    space: IdSpace,
    entry: &mut R,
) -> Option<()> {
    let moved = way.map(ids, space, i32::try_from(entry.to_u32()).ok()?)?;
    *entry = R::from_u32(u32::try_from(moved).ok()?)?;
    Some(())
}

fn holder_set<R: azalea_registry::Registry, K: AzBuf>(
    ids: &Ids,
    way: Way,
    space: IdSpace,
    set: &mut azalea_registry::HolderSet<R, K>,
) -> Option<()> {
    match set {
        azalea_registry::HolderSet::Direct { contents } => contents
            .iter_mut()
            .try_for_each(|entry| registry_entry(ids, way, space, entry)),
        azalea_registry::HolderSet::Named { .. } => Some(()),
    }
}

fn lazy_reference(
    ids: &Ids,
    way: Way,
    registry: LazyRegistry,
    r: &mut Reader,
    out: &mut Vec<u8>,
) -> Option<bool> {
    if !ids.v774() {
        return Some(false);
    }
    match way {
        Way::In => {
            if r.u8()? != 0 {
                return Some(false);
            }
            let len = usize::try_from(r.varint()?).ok()?;
            let key = Identifier::new(std::str::from_utf8(r.take(len)?).ok()?);
            let id = ORDER.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .and_then(|order| order.id(registry, &key))
            });
            let Some(id) = id else {
                trail::fail(trail::Why::Shape(
                    "a registry key the server's registry_data did not list",
                ));
                return None;
            };
            let id = i32::try_from(id).ok()?;
            write_varint(
                out,
                if registry.inline_holder() {
                    id.checked_add(1)?
                } else {
                    id
                },
            );
            Some(true)
        }
        Way::Out => {
            out.push(1);
            Some(false)
        }
    }
}

fn sound_entry(
    ids: &Ids,
    way: Way,
    holder: &mut azalea_registry::Holder<
        azalea_registry::builtin::SoundEvent,
        azalea_core::sound::CustomSound,
    >,
) -> Option<()> {
    match holder {
        azalea_registry::Holder::Reference(entry) => {
            registry_entry(ids, way, IdSpace::SoundEvent, entry)
        }
        azalea_registry::Holder::Direct(_) => Some(()),
    }
}

#[inline]
fn copied_count(r: &mut Reader, out: &mut Vec<u8>) -> Option<usize> {
    let n = r.count()?;
    write_varint(out, n as i32);
    Some(n)
}

fn flag(r: &mut Reader, out: &mut Vec<u8>) -> Option<bool> {
    let b = r.u8()?;
    out.push(b);
    Some(b != 0)
}

fn block_predicate(ids: &Ids, way: Way, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    if flag(r, out)? {
        let n = r.varint()?;
        write_varint(out, n);
        if n == 0 {
            identifier(r, out)?;
        }
        for _ in 1..n {
            write_varint(out, way.map(ids, IdSpace::Block, r.varint()?)?);
        }
    }
    if flag(r, out)? {
        let n = copied_count(r, out)?;
        for _ in 0..n {
            identifier(r, out)?;
            if flag(r, out)? {
                identifier(r, out)?;
            } else {
                for _ in 0..2 {
                    if flag(r, out)? {
                        identifier(r, out)?;
                    }
                }
            }
        }
    }
    if flag(r, out)? {
        nbt_tag(r, out)?;
    }
    exact_components(ids, way, r, out)?;
    let partial = copied_count(r, out)?;
    for _ in 0..partial {
        let predicate_type = flag(r, out)?;
        let id = r.varint()?;
        let id = if predicate_type {
            id
        } else {
            way.map(ids, IdSpace::DataComponentType, id)?
        };
        write_varint(out, id);
        nbt_tag(r, out)?;
    }
    Some(())
}

fn tag_or_holder_set(ids: &Ids, way: Way, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    if !ids.v774() {
        return copy_holder_set(r, out);
    }
    match way {
        Way::In => write_varint(out, 0),
        Way::Out => {
            if r.varint()? != 0 {
                trail::fail(trail::Why::Shape(
                    "a direct holder set where the wire version takes one tag key",
                ));
                return None;
            }
        }
    }
    identifier(r, out)
}

fn copy_holder_set(r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    let n = r.varint()?;
    write_varint(out, n);
    if n == 0 {
        return identifier(r, out);
    }
    for _ in 1..n {
        write_varint(out, r.varint()?);
    }
    Some(())
}

fn entity_data(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let mut out = Vec::with_capacity(body.len() + 8);
    write_varint(&mut out, r.varint()?);

    let mut probe = Vec::new();
    loop {
        let index = r.u8()?;
        out.push(index);
        if index == 0xFF {
            return Some(out.into_boxed_slice());
        }
        let serializer = ids
            .to_native
            .map(IdSpace::EntityDataSerializer, r.varint()?)?;
        write_varint(&mut out, serializer);

        match serializer {
            SERIALIZER_ITEM_STACK => {
                item_stack(ids, &mut r, &mut out)?;
                continue;
            }
            SERIALIZER_BLOCK_STATE | SERIALIZER_OPTIONAL_BLOCK_STATE => {
                let id = state(ids, r.varint()?)?;
                write_varint(&mut out, id);
                continue;
            }
            SERIALIZER_PARTICLE => {
                particle(ids, &mut r, &mut out, &mut probe)?;
                continue;
            }
            SERIALIZER_PARTICLES => {
                let count = copied_count(&mut r, &mut out)?;
                for _ in 0..count {
                    particle(ids, &mut r, &mut out, &mut probe)?;
                }
                continue;
            }
            _ => {}
        }

        copy_payload(&mut r, &mut out, &mut probe, serializer, |cursor| {
            azalea::entity::EntityDataValue::azalea_read(cursor).is_ok()
        })?;
    }
}

fn stacks(
    ids: &Ids,
    body: &[u8],
    header: usize,
    counted: bool,
    trailing: usize,
) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let mut out = Vec::with_capacity(body.len() + 16);
    for _ in 0..header {
        write_varint(&mut out, r.varint()?);
    }
    let count = if counted {
        copied_count(&mut r, &mut out)?
    } else {
        1
    };
    for _ in 0..count {
        item_stack(ids, &mut r, &mut out)?;
    }
    for _ in 0..trailing {
        item_stack(ids, &mut r, &mut out)?;
    }
    Some(out.into_boxed_slice())
}

fn container_set_content(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    stacks(ids, body, 2, true, 1)
}

fn set_cursor_item(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    stacks(ids, body, 0, false, 0)
}

fn set_player_inventory(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    stacks(ids, body, 1, false, 0)
}

const SLOT_DISPLAY_TO_NATIVE: [i32; 8] = [0, 1, 4, 5, 6, 8, 9, 10];

const SLOT_DISPLAY_WITH_ANY_POTION: i32 = 2;
const SLOT_DISPLAY_ONLY_WITH_COMPONENT: i32 = 3;
const SLOT_DISPLAY_ITEM: i32 = 4;
const SLOT_DISPLAY_ITEM_STACK: i32 = 5;
const SLOT_DISPLAY_TAG: i32 = 6;
const SLOT_DISPLAY_DYED: i32 = 7;
const SLOT_DISPLAY_SMITHING_TRIM: i32 = 8;
const SLOT_DISPLAY_WITH_REMAINDER: i32 = 9;
const SLOT_DISPLAY_COMPOSITE: i32 = 10;

fn update_recipes(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let mut out = Vec::with_capacity(body.len() + 64);

    let sets = copied_count(&mut r, &mut out)?;
    for _ in 0..sets {
        identifier(&mut r, &mut out)?;
        let items = copied_count(&mut r, &mut out)?;
        for _ in 0..items {
            item(ids, &mut r, &mut out)?;
        }
    }

    let entries = copied_count(&mut r, &mut out)?;
    for _ in 0..entries {
        ingredient(ids, &mut r, &mut out)?;
        slot_display(ids, &mut r, &mut out)?;
    }

    (r.remaining() == 0).then(|| out.into_boxed_slice())
}

fn identifier(r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    let len = copied_count(r, out)?;
    out.extend_from_slice(r.take(len)?);
    Some(())
}

fn item(ids: &Ids, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    let id = Way::In.map(ids, IdSpace::Item, r.varint()?)?;
    write_varint(out, id);
    Some(())
}

fn ingredient(ids: &Ids, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    let size = copied_count(r, out)?;
    if size == 0 {
        return identifier(r, out);
    }
    for _ in 1..size {
        item(ids, r, out)?;
    }
    Some(())
}

fn slot_display(ids: &Ids, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    let kind = r.varint()?;
    let native = if ids.v774() {
        *SLOT_DISPLAY_TO_NATIVE.get(usize::try_from(kind).ok()?)?
    } else {
        kind
    };
    write_varint(out, native);
    match native {
        SLOT_DISPLAY_ITEM => item(ids, r, out)?,
        SLOT_DISPLAY_ITEM_STACK => stack_template(ids, r, out)?,
        SLOT_DISPLAY_TAG => {
            write_varint(out, 0);
            identifier(r, out)?;
        }
        SLOT_DISPLAY_WITH_ANY_POTION => slot_display(ids, r, out)?,
        SLOT_DISPLAY_ONLY_WITH_COMPONENT => {
            slot_display(ids, r, out)?;
            write_varint(
                out,
                Way::In.map(ids, IdSpace::DataComponentType, r.varint()?)?,
            );
        }
        SLOT_DISPLAY_SMITHING_TRIM => {
            slot_display(ids, r, out)?;
            slot_display(ids, r, out)?;
            let pattern = r.varint()?;
            if pattern == 0 {
                trail::fail(trail::Why::Shape(
                    "an inline trim pattern in a smithing_trim slot display is not walked",
                ));
                return None;
            }
            write_varint(out, pattern);
        }
        SLOT_DISPLAY_DYED | SLOT_DISPLAY_WITH_REMAINDER => {
            slot_display(ids, r, out)?;
            slot_display(ids, r, out)?;
        }
        SLOT_DISPLAY_COMPOSITE => {
            let count = copied_count(r, out)?;
            for _ in 0..count {
                slot_display(ids, r, out)?;
            }
        }
        _ => {}
    }
    Some(())
}

fn stack_template(ids: &Ids, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    if !ids.v774() {
        item(ids, r, out)?;
        write_varint(out, r.varint()?);
        return patch(ids, Way::In, r, out);
    }
    let mut stack = Vec::new();
    item_stack(ids, r, &mut stack)?;
    let mut s = Reader::new(&stack);
    let count = s.varint()?;
    if count <= 0 {
        trail::fail(trail::Why::Shape(
            "an empty stack where 775 holds a template, which cannot be empty",
        ));
        return None;
    }
    write_varint(out, s.varint()?);
    write_varint(out, count);
    out.extend_from_slice(s.rest());
    Some(())
}

fn nbt_tag(r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    let mut cursor = std::io::Cursor::new(r.rest());
    simdnbt::borrow::read_optional_tag(&mut cursor).ok()?;
    let length = usize::try_from(cursor.position()).ok()?;
    out.extend_from_slice(r.take(length)?);
    Some(())
}

fn update_advancements(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let mut out = Vec::with_capacity(body.len() + 16);
    out.push(r.u8()?);
    let added = copied_count(&mut r, &mut out)?;
    for _ in 0..added {
        let mut position: &[u8] = &[0; 8];
        identifier(&mut r, &mut out)?;
        if flag(&mut r, &mut out)? {
            identifier(&mut r, &mut out)?;
        }
        if flag(&mut r, &mut out)? {
            nbt_tag(&mut r, &mut out)?;
            nbt_tag(&mut r, &mut out)?;
            stack_template(ids, &mut r, &mut out)?;
            write_varint(&mut out, r.varint()?);
            let flags = r.take(4)?;
            out.extend_from_slice(flags);
            if flags[3] & 1 != 0 {
                identifier(&mut r, &mut out)?;
            }
            position = r.take(8)?;
        }
        let groups = copied_count(&mut r, &mut out)?;
        for _ in 0..groups {
            let names = copied_count(&mut r, &mut out)?;
            for _ in 0..names {
                identifier(&mut r, &mut out)?;
            }
        }
        out.push(r.u8()?);
        out.extend_from_slice(position);
    }
    out.extend_from_slice(r.rest());
    Some(out.into_boxed_slice())
}

fn recipe_book_add(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let mut out = Vec::with_capacity(body.len() + 16);
    let entries = copied_count(&mut r, &mut out)?;
    for _ in 0..entries {
        write_varint(&mut out, r.varint()?);
        recipe_display(ids, &mut r, &mut out)?;
        write_varint(&mut out, r.varint()?);
        write_varint(&mut out, r.varint()?);
        if flag(&mut r, &mut out)? {
            let n = copied_count(&mut r, &mut out)?;
            for _ in 0..n {
                ingredient(ids, &mut r, &mut out)?;
            }
        }
        out.push(r.u8()?);
    }
    out.push(r.u8()?);
    (r.remaining() == 0).then(|| out.into_boxed_slice())
}

fn place_ghost_recipe(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let mut out = Vec::with_capacity(body.len() + 16);
    write_varint(&mut out, r.varint()?);
    recipe_display(ids, &mut r, &mut out)?;
    (r.remaining() == 0).then(|| out.into_boxed_slice())
}

fn recipe_display(ids: &Ids, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    let kind = r.varint()?;
    write_varint(out, kind);
    match kind {
        0 => {
            slot_display_list(ids, r, out)?;
            slot_displays(ids, 2, r, out)?;
        }
        1 => {
            write_varint(out, r.varint()?);
            write_varint(out, r.varint()?);
            slot_display_list(ids, r, out)?;
            slot_displays(ids, 2, r, out)?;
        }
        2 => {
            slot_displays(ids, 4, r, out)?;
            write_varint(out, r.varint()?);
            out.extend_from_slice(r.take(4)?);
        }
        3 => slot_displays(ids, 3, r, out)?,
        4 => slot_displays(ids, 5, r, out)?,
        _ => return None,
    }
    Some(())
}

fn slot_displays(ids: &Ids, n: usize, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    for _ in 0..n {
        slot_display(ids, r, out)?;
    }
    Some(())
}

fn slot_display_list(ids: &Ids, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    let n = copied_count(r, out)?;
    slot_displays(ids, n, r, out)
}

fn merchant_offers(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let mut out = Vec::with_capacity(body.len() + 16);
    write_varint(&mut out, r.varint()?);
    let offers = copied_count(&mut r, &mut out)?;
    for _ in 0..offers {
        item_cost(ids, &mut r, &mut out)?;
        item_stack(ids, &mut r, &mut out)?;
        if flag(&mut r, &mut out)? {
            item_cost(ids, &mut r, &mut out)?;
        }
        out.extend_from_slice(r.take(1 + 6 * 4)?);
    }
    out.extend_from_slice(r.rest());
    Some(out.into_boxed_slice())
}

fn item_cost(ids: &Ids, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    item(ids, r, out)?;
    write_varint(out, r.varint()?);
    exact_components(ids, Way::In, r, out)
}

fn exact_components(ids: &Ids, way: Way, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    let exact = r.count()?;
    let counted = out.len();
    write_varint(out, exact as i32);
    let mut kept = 0;
    for _ in 0..exact {
        kept += i32::from(component(ids, way, r, out)?);
    }
    if kept != exact as i32 {
        let mut count = Vec::with_capacity(5);
        write_varint(&mut count, kept);
        out.splice(counted..counted + varint_len(exact as i32), count)
            .for_each(drop);
    }
    Some(())
}

fn container_set_slot(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let mut out = Vec::with_capacity(body.len() + 4);
    write_varint(&mut out, r.varint()?);
    write_varint(&mut out, r.varint()?);
    out.extend_from_slice(r.take(2)?);
    item_stack(ids, &mut r, &mut out)?;
    Some(out.into_boxed_slice())
}

fn set_equipment(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let mut out = Vec::with_capacity(body.len() + 8);
    write_varint(&mut out, r.varint()?);
    loop {
        let slot = r.u8()?;
        out.push(slot);
        item_stack(ids, &mut r, &mut out)?;
        if slot & 0x80 == 0 {
            return Some(out.into_boxed_slice());
        }
    }
}

fn hashed_stack(ids: &Ids, r: &mut Reader, out: &mut Vec<u8>) -> Option<bool> {
    if !flag(r, out)? {
        return Some(true);
    }

    let mut ok = true;
    back(ids, IdSpace::Item, r.varint()?, out, &mut ok);
    write_varint(out, r.varint()?);
    let added = copied_count(r, out)?;
    for _ in 0..added {
        back(ids, IdSpace::DataComponentType, r.varint()?, out, &mut ok);
        out.extend_from_slice(r.take(4)?);
    }
    let removed = copied_count(r, out)?;
    for _ in 0..removed {
        back(ids, IdSpace::DataComponentType, r.varint()?, out, &mut ok);
    }
    Some(ok)
}

fn back(ids: &Ids, space: IdSpace, raw: i32, out: &mut Vec<u8>, ok: &mut bool) {
    let id = Way::Out.map(ids, space, raw);
    *ok &= id.is_some();
    write_varint(out, id.unwrap_or_default());
}

fn container_click(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let mut out = Vec::with_capacity(body.len());
    write_varint(&mut out, r.varint()?);
    write_varint(&mut out, r.varint()?);
    out.extend_from_slice(r.take(2 + 1)?);
    write_varint(&mut out, r.varint()?);

    let count = r.count()?;
    let mut slots = Vec::new();
    let mut ok = true;
    for _ in 0..count {
        slots.extend_from_slice(r.take(2)?);
        ok &= hashed_stack(ids, &mut r, &mut slots)?;
    }
    if ok {
        write_varint(&mut out, count as i32);
        out.extend_from_slice(&slots);
    } else {
        write_varint(&mut out, 0);
        crate::log_warn!(
            "proto",
            "container_click: changed_slots sent empty so the server resyncs: {}",
            trail::reason()
        );
    }

    let carried = out.len();
    if !hashed_stack(ids, &mut r, &mut out)? {
        out.truncate(carried);
        out.push(0);
        crate::log_warn!(
            "proto",
            "container_click: the carried item was sent empty: {}",
            trail::reason()
        );
    }
    Some(out.into_boxed_slice())
}

fn creative_slot(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let mut out = Vec::with_capacity(body.len() + 4);
    out.extend_from_slice(r.take(2)?);

    let count = r.varint()?;
    write_varint(&mut out, count);
    if count <= 0 {
        return Some(out.into_boxed_slice());
    }

    let Some(item) = ids.from_native.map(IdSpace::Item, r.varint()?) else {
        crate::log_warn!(
            "net",
            "clearing a creative slot: this server's version has no id for the vanilla item put in it"
        );
        out.truncate(2);
        write_varint(&mut out, 0);
        return Some(out.into_boxed_slice());
    };
    write_varint(&mut out, item);

    let with_payload = r.count()?;
    let without = r.count()?;
    let (mut kept_with, mut kept_without) = (0, 0);
    let mut body = Vec::with_capacity(r.rest().len());
    let mut dropped = false;
    let mut nested_payload = Vec::new();
    for _ in 0..with_payload {
        let native = r.varint()?;
        let length = r.count()?;
        let payload = r.take(length)?;
        let Some(kind) = ids.from_native.map(IdSpace::DataComponentType, native) else {
            dropped = true;
            continue;
        };
        let payload = match u32::try_from(native)
            .ok()
            .and_then(DataComponentKind::from_u32)
        {
            Some(native_kind) => {
                nested_payload.clear();
                let mut pr = Reader::new(payload);
                match nested(ids, Way::Out, native_kind, &mut pr, &mut nested_payload) {
                    Some(false) => {
                        nested_payload.extend_from_slice(pr.rest());
                        &nested_payload[..]
                    }
                    Some(true) if pr.remaining() == 0 => &nested_payload[..],
                    _ => {
                        dropped = true;
                        continue;
                    }
                }
            }
            None => payload,
        };
        write_varint(&mut body, kind);
        write_varint(&mut body, payload.len() as i32);
        body.extend_from_slice(payload);
        kept_with += 1;
    }
    for _ in 0..without {
        let Some(kind) = ids.from_native.map(IdSpace::DataComponentType, r.varint()?) else {
            dropped = true;
            continue;
        };
        write_varint(&mut body, kind);
        kept_without += 1;
    }
    if dropped {
        crate::log_warn!(
            "net",
            "creative slot: left off components this server cannot take: {}",
            trail::reason()
        );
    }
    write_varint(&mut out, kept_with);
    write_varint(&mut out, kept_without);
    out.extend_from_slice(&body);
    Some(out.into_boxed_slice())
}

fn update_tags(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let mut out = Vec::with_capacity(body.len());
    let registries = copied_count(&mut r, &mut out)?;
    let mut moved = Vec::new();
    for _ in 0..registries {
        let at = r.pos();
        let len = r.count()?;
        let name = std::str::from_utf8(r.take(len)?).ok()?;
        out.extend_from_slice(r.slice_from(at));
        let space = IdSpace::of_registry(name.strip_prefix("minecraft:").unwrap_or(name));
        let tags = copied_count(&mut r, &mut out)?;
        for _ in 0..tags {
            identifier(&mut r, &mut out)?;
            let n = r.count()?;
            moved.clear();
            for _ in 0..n {
                let id = r.varint()?;
                match space {
                    Some(space) => moved.extend(ids.to_native.map(space, id)),
                    None => moved.push(id),
                }
            }
            write_varint(&mut out, moved.len() as i32);
            for id in &moved {
                write_varint(&mut out, *id);
            }
        }
    }
    (r.remaining() == 0).then(|| out.into_boxed_slice())
}

fn level_particles(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let head = r.take(1 + 1 + 3 * 8 + 3 * 4)?;
    let speed = r.take(4)?;
    let count = i32::from_be_bytes(r.take(4)?.try_into().ok()?);
    let mut out = Vec::with_capacity(body.len() + 16);
    particle(ids, &mut r, &mut out, &mut Vec::new())?;
    out.extend_from_slice(head);
    for _ in 0..3 {
        out.extend_from_slice(speed);
    }
    write_varint(&mut out, count);
    write_varint(&mut out, 0);
    Some(out.into_boxed_slice())
}

fn explode(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let mut out = Vec::with_capacity(body.len() + 8);
    out.extend_from_slice(r.take(3 * 8 + 4 + 4)?);
    if flag(&mut r, &mut out)? {
        out.extend_from_slice(r.take(3 * 8)?);
    }

    let mut probe = Vec::new();
    particle(ids, &mut r, &mut out, &mut probe)?;
    sound_holder(ids, &mut r, &mut out)?;

    let count = copied_count(&mut r, &mut out)?;
    for _ in 0..count {
        particle(ids, &mut r, &mut out, &mut probe)?;
        out.extend_from_slice(r.take(4 + 4)?);
        write_varint(&mut out, r.varint()?);
    }
    out.push(1);
    Some(out.into_boxed_slice())
}

fn sound(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let mut out = Vec::with_capacity(body.len() + 2);
    sound_holder(ids, &mut r, &mut out)?;
    out.extend_from_slice(r.rest());
    Some(out.into_boxed_slice())
}

fn block_event(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let mut out = Vec::with_capacity(body.len() + 1);
    out.extend_from_slice(r.take(8 + 1 + 1)?);
    let id = block(ids, r.varint()?)?;
    write_varint(&mut out, id);
    Some(out.into_boxed_slice())
}

const STAT_MINED: i32 = 0;
const STAT_DROPPED: i32 = 5;
const STAT_KILLED: i32 = 6;
const STAT_KILLED_BY: i32 = 7;
const STAT_CUSTOM: i32 = 8;

const CUSTOM_STAT_INSERTED: i32 = 61;

fn award_stats(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let count = r.count()?;
    let mut out = Vec::with_capacity(body.len() + count.min(body.len()));
    write_varint(&mut out, count as i32);
    for _ in 0..count {
        let kind = r.varint()?;
        write_varint(&mut out, kind);
        let value = r.varint()?;
        let value = match kind {
            STAT_MINED => block(ids, value)?,
            k if (STAT_MINED + 1..=STAT_DROPPED).contains(&k) => {
                ids.to_native.map(IdSpace::Item, value)?
            }
            STAT_KILLED | STAT_KILLED_BY => ids.to_native.map(IdSpace::EntityType, value)?,
            STAT_CUSTOM if value >= CUSTOM_STAT_INSERTED => value + 1,
            _ => value,
        };
        write_varint(&mut out, value);
        write_varint(&mut out, r.varint()?);
    }
    Some(out.into_boxed_slice())
}

fn add_entity(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    r.varint()?;
    r.take(16)?;
    let id_and_uuid = r.slice_from(0);
    let kind = ids.to_native.map(IdSpace::EntityType, r.varint()?)?;
    let mut out = Vec::with_capacity(body.len() + 1);
    out.extend_from_slice(id_and_uuid);
    write_varint(&mut out, kind);
    if kind != EntityKind::FallingBlock.to_u32() as i32 {
        out.extend_from_slice(r.rest());
        return Some(out.into_boxed_slice());
    }
    let before_data = r.pos();
    r.take(3 * 8)?;
    lp_vec3(&mut r)?;
    r.take(3)?;
    out.extend_from_slice(&body[before_data..r.pos()]);
    let data = state(ids, r.varint()?)?;
    write_varint(&mut out, data);
    Some(out.into_boxed_slice())
}

fn update_attributes(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let mut out = Vec::with_capacity(body.len());
    write_varint(&mut out, r.varint()?);
    let n = copied_count(&mut r, &mut out)?;
    for _ in 0..n {
        write_varint(&mut out, Way::In.map(ids, IdSpace::Attribute, r.varint()?)?);
        out.extend_from_slice(r.take(8)?);
        let modifiers = copied_count(&mut r, &mut out)?;
        for _ in 0..modifiers {
            identifier(&mut r, &mut out)?;
            out.extend_from_slice(r.take(8)?);
            write_varint(&mut out, r.varint()?);
        }
    }
    (r.remaining() == 0).then(|| out.into_boxed_slice())
}

const NO_BLOCK_ENTITY_TYPE: i32 = 49;

fn block_entity_data(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let pos = r.take(8)?;
    let kind = ids
        .to_native
        .map(IdSpace::BlockEntityType, r.varint()?)
        .unwrap_or(NO_BLOCK_ENTITY_TYPE);
    let mut out = Vec::with_capacity(body.len());
    out.extend_from_slice(pos);
    write_varint(&mut out, kind);
    out.extend_from_slice(r.rest());
    Some(out.into_boxed_slice())
}

const LEVEL_EVENT_DESTROY_BLOCK: u32 = 2001;
const LEVEL_EVENT_BRUSH_COMPLETE: u32 = 3008;

fn level_event(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let event = r.take(4)?;
    let kind = u32::from_be_bytes(event.try_into().ok()?);
    if !matches!(kind, LEVEL_EVENT_DESTROY_BLOCK | LEVEL_EVENT_BRUSH_COMPLETE) {
        return Some(body.into());
    }
    let pos = r.take(8)?;
    let data = state(ids, i32::from_be_bytes(r.take(4)?.try_into().ok()?))?;

    let mut out = Vec::with_capacity(body.len());
    out.extend_from_slice(event);
    out.extend_from_slice(pos);
    out.extend_from_slice(&data.to_be_bytes());
    out.extend_from_slice(r.rest());
    Some(out.into_boxed_slice())
}

fn block_update(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let pos = r.take(8)?;
    let id = state(ids, r.varint()?)?;
    let mut out = Vec::with_capacity(8 + varint_len(id));
    out.extend_from_slice(pos);
    write_varint(&mut out, id);
    Some(out.into_boxed_slice())
}

fn section_blocks_update(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let section = r.take(8)?;
    let count = r.count()?;

    let mut out = Vec::with_capacity(body.len() + count.min(body.len()));
    out.extend_from_slice(section);
    write_varint(&mut out, count as i32);
    for _ in 0..count {
        let packed = r.varlong()? as u64;
        let id = state(ids, i32::try_from(packed >> 12).ok()?)?;
        write_varlong(
            &mut out,
            ((i64::from(id) as u64) << 12 | (packed & 0xFFF)) as i64,
        );
    }
    Some(out.into_boxed_slice())
}

const SECTION_STATES: usize = 4096;
const SECTION_BIOMES: usize = 64;
const STATES_INDIRECT_MAX: u8 = 8;
const BIOMES_INDIRECT_MAX: u8 = 3;

fn level_chunk(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    match rewrite_level_chunk(ids, body) {
        Ok(out) => Some(out),
        Err(why) => {
            crate::log_error!(
                "proto",
                "{why}. The wire's body is passing through untranslated and will not \
                 decode as {}; that column is lost",
                NATIVE.name
            );
            None
        }
    }
}

fn rewrite_level_chunk(ids: &Ids, body: &[u8]) -> Result<Box<[u8]>, String> {
    let mut r = Reader::new(body);
    let pos = r
        .u64()
        .ok_or_else(|| "a chunk packet ended before its position".to_owned())?;
    let (x, z) = ((pos >> 32) as i32, pos as i32);
    let short = |what: &str| format!("chunk {x},{z} ended early reading {what}");

    let heightmaps = r.count().ok_or_else(|| short("the heightmap count"))?;
    for _ in 0..heightmaps {
        r.varint().ok_or_else(|| short("a heightmap kind"))?;
        let longs = r.count().ok_or_else(|| short("a heightmap length"))?;
        r.take(longs.checked_mul(8).ok_or_else(|| short("a heightmap"))?)
            .ok_or_else(|| short("a heightmap"))?;
    }
    let head = r.slice_from(0);
    let length = r.count().ok_or_else(|| short("the section blob length"))?;
    let blob = r.take(length).ok_or_else(|| short("the section blob"))?;

    let sections = sections(ids, blob).map_err(|why| {
        format!("chunk {x},{z} was not translated: {why} (the blob is {length} bytes)")
    })?;
    let mut block_entities = Vec::new();
    chunk_block_entities(ids, &mut r, &mut block_entities).ok_or_else(|| {
        format!("chunk {x},{z} was not translated: its block entities did not walk")
    })?;
    let mut light = Vec::with_capacity(r.remaining());
    light_data(&mut r, &mut light)
        .ok_or_else(|| format!("chunk {x},{z}: its light data did not walk"))?;

    let mut out =
        Vec::with_capacity(head.len() + 5 + sections.len() + block_entities.len() + light.len());
    out.extend_from_slice(head);
    let length = i32::try_from(sections.len())
        .map_err(|_| format!("chunk {x},{z} rewrote to a blob too long to length-prefix"))?;
    write_varint(&mut out, length);
    out.extend_from_slice(&sections);
    out.extend_from_slice(&block_entities);
    out.extend_from_slice(&light);
    Ok(out.into_boxed_slice())
}

fn chunk_block_entities(ids: &Ids, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    let n = r.count()?;
    let mut kept = 0;
    let mut entries = Vec::new();
    for _ in 0..n {
        let start = entries.len();
        entries.extend_from_slice(r.take(1 + 2)?);
        let kind = ids.to_native.map(IdSpace::BlockEntityType, r.varint()?);
        if let Some(kind) = kind {
            write_varint(&mut entries, kind);
        }
        nbt_tag(r, &mut entries)?;
        if kind.is_some() {
            kept += 1;
        } else {
            entries.truncate(start);
        }
    }
    write_varint(out, kept);
    out.extend_from_slice(&entries);
    Some(())
}

#[derive(Debug)]
enum Bail {
    Short,
    NoTarget(i32),
    TooWide { id: i32, bits: u8 },
    BadWidth(u8),
}

#[derive(Debug)]
struct Failure {
    bail: Bail,
    section: usize,
    part: &'static str,
    at: usize,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "section {} {}, at blob byte {}: ",
            self.section, self.part, self.at
        )?;
        match self.bail {
            Bail::Short => write!(f, "the blob ended early"),
            Bail::NoTarget(id) => {
                write!(f, "wire block state {id} has no {} id", NATIVE.name)
            }
            Bail::TooWide { id, bits } => write!(
                f,
                "wire block state {id} moved to an id too wide for the {bits}-bit \
                 container the server packed"
            ),
            Bail::BadWidth(bits) => {
                write!(f, "a container claimed {bits} bits per entry")
            }
        }
    }
}

fn sections(ids: &Ids, blob: &[u8]) -> Result<Vec<u8>, Failure> {
    let mut r = Reader::new(blob);
    let mut out = Vec::with_capacity(blob.len() + 64);
    let mut section = 0;
    while r.remaining() > 0 {
        let Some(count) = r.take(2) else {
            let bail = Bail::Short;
            return Err(Failure {
                bail,
                section,
                part: "the block count",
                at: r.pos(),
            });
        };
        out.extend_from_slice(count);
        if ids.v774() {
            out.extend_from_slice(&[0, 0]);
        } else {
            let Some(fluids) = r.take(2) else {
                let bail = Bail::Short;
                return Err(Failure {
                    bail,
                    section,
                    part: "the fluid count",
                    at: r.pos(),
                });
            };
            out.extend_from_slice(fluids);
        }
        if let Err(bail) = container(
            ids,
            &mut r,
            &mut out,
            SECTION_STATES,
            STATES_INDIRECT_MAX,
            Widths::States(global_bits(ids)),
        ) {
            return Err(Failure {
                bail,
                section,
                part: "block states",
                at: r.pos(),
            });
        }
        if let Err(bail) = container(
            ids,
            &mut r,
            &mut out,
            SECTION_BIOMES,
            BIOMES_INDIRECT_MAX,
            Widths::Biomes(<Biome as PalletedContainerKind>::storage_bits),
        ) {
            return Err(Failure {
                bail,
                section,
                part: "biomes",
                at: r.pos(),
            });
        }
        section += 1;
    }
    Ok(out)
}

#[derive(Clone, Copy)]
enum Widths {
    States((u8, u8)),
    Biomes(fn(u8) -> u8),
}

fn global_bits(ids: &Ids) -> (u8, u8) {
    let bits = |count: i32| (32 - (count.max(1) - 1).leading_zeros()) as u8;
    (
        bits(ids.to_native.source_len(IdSpace::BlockState)),
        bits(ids.to_native.target_len(IdSpace::BlockState)),
    )
}

fn container(
    ids: &Ids,
    r: &mut Reader,
    out: &mut Vec<u8>,
    size: usize,
    indirect_max: u8,
    widths: Widths,
) -> Result<(), Bail> {
    let sent = r.u8().ok_or(Bail::Short)?;
    let remap = matches!(widths, Widths::States(_));
    let (bits, out_bits) = match widths {
        Widths::Biomes(width) => (width(sent), width(sent)),
        Widths::States((wire, native)) => match sent {
            0 => (0, 0),
            1..=4 => (4, 4),
            5..=8 => (sent, sent),
            _ => (sent.max(wire), sent.max(native)),
        },
    };
    if bits > 32 || out_bits > 32 {
        return Err(Bail::BadWidth(sent));
    }
    out.push(out_bits);

    let id = |r: &mut Reader, out: &mut Vec<u8>| -> Result<(), Bail> {
        let raw = r.varint().ok_or(Bail::Short)?;
        let moved = if remap {
            state(ids, raw).ok_or(Bail::NoTarget(raw))?
        } else {
            raw
        };
        write_varint(out, moved);
        Ok(())
    };

    if bits == 0 {
        id(r, out)?;
        return Ok(());
    }
    if bits <= indirect_max {
        let entries = r.count().ok_or(Bail::Short)?;
        write_varint(out, entries as i32);
        for _ in 0..entries {
            id(r, out)?;
        }
    }

    let per_long = 64 / usize::from(bits);
    let longs = size.div_ceil(per_long);
    let packed = r
        .take(longs.checked_mul(8).ok_or(Bail::Short)?)
        .ok_or(Bail::Short)?;

    if bits > indirect_max && remap {
        let mask = (1u64 << bits) - 1;
        let out_mask = (1u64 << out_bits) - 1;
        let out_per_long = 64 / usize::from(out_bits);
        let mut index = 0;
        let mut rewritten = 0u64;
        let mut filled = 0;
        for word in packed.chunks_exact(8) {
            let word = u64::from_be_bytes(word.try_into().map_err(|_| Bail::Short)?);
            for slot in 0..per_long {
                if index >= size {
                    break;
                }
                let raw = i32::try_from((word >> (slot * usize::from(bits))) & mask)
                    .map_err(|_| Bail::Short)?;
                let moved = state(ids, raw).ok_or(Bail::NoTarget(raw))?;
                let moved = u64::try_from(moved).map_err(|_| Bail::TooWide { id: raw, bits })?;
                if moved > out_mask {
                    return Err(Bail::TooWide {
                        id: raw,
                        bits: out_bits,
                    });
                }
                rewritten |= moved << (filled * usize::from(out_bits));
                filled += 1;
                index += 1;
                if filled == out_per_long {
                    out.extend_from_slice(&rewritten.to_be_bytes());
                    rewritten = 0;
                    filled = 0;
                }
            }
        }
        if filled > 0 {
            out.extend_from_slice(&rewritten.to_be_bytes());
        }
    } else {
        out.extend_from_slice(packed);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
