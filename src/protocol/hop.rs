use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, OnceLock};

use azalea_protocol::packets::PROTOCOL_26_4;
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

const RENAMED: &[(&str, &str)] = &[
    ("spectator_action", "spectate_entity"),
    ("key", "hello"),
    ("setup_compression", "login_compression"),
];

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
    ("transfer", transfer_778),
];

const LAYOUT_IN: &[(&str, Rewrite)] = &[("login", login), ("set_player_team", set_player_team)];

const V774: HopSpec = HopSpec {
    protocol: 774,
    login: LOGIN_LAYOUT,
    configuration: CONFIGURATION,
    layout_in: LAYOUT_IN,
    inbound: &[
        ("set_time", set_time),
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
        ("sound", sound),
        ("sound_entity", sound),
        ("update_recipes", update_recipes),
        ("recipe_book_add", recipe_book_add),
        ("place_ghost_recipe", place_ghost_recipe),
        ("update_advancements", update_advancements),
        ("merchant_offers", merchant_offers),
        ("open_screen", open_screen),
        ("update_tags", update_tags),
    ],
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
        ("sound", sound),
        ("sound_entity", sound),
        ("update_recipes", update_recipes),
        ("recipe_book_add", recipe_book_add),
        ("place_ghost_recipe", place_ghost_recipe),
        ("update_advancements", update_advancements),
        ("merchant_offers", merchant_offers),
        ("open_screen", open_screen),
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

const V777: HopSpec = HopSpec {
    protocol: 777,
    login: LOGIN_LAYOUT,
    configuration: CONFIGURATION,
    layout_in: &[],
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
        ("sound", sound),
        ("sound_entity", sound),
        ("update_recipes", update_recipes),
        ("recipe_book_add", recipe_book_add),
        ("place_ghost_recipe", place_ghost_recipe),
        ("update_advancements", update_advancements),
        ("merchant_offers", merchant_offers),
        ("open_screen", open_screen),
        ("update_tags", update_tags),
    ],
    outbound: V775.outbound,
    layout_out: &[],
};

const V776: HopSpec = HopSpec {
    protocol: 776,
    login: LOGIN_LAYOUT,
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

const LAYOUT_IN_778: &[(&str, Rewrite)] = &[
    ("transfer", transfer_778),
    ("explode", explode_778),
    ("entity_position_sync", entity_position_sync_778),
    ("move_entity_pos", move_entity_pos_778),
    ("move_entity_pos_rot", move_entity_pos_rot_778),
    ("login", login_778),
    ("respawn", respawn_778),
    ("commands", commands_778),
    ("debug/entity_value", debug_entity_value_778),
    ("chunks_biomes", chunks_biomes_778),
    ("level_particles", level_particles_778),
];

const LAYOUT_OUT_778: &[(&str, &str, Rewrite)] =
    &[("player_action", "player_action", player_action_778)];

#[derive(Clone, Copy, Default)]
struct Stages {
    layout: Option<Rewrite>,
    layout_777: Option<Rewrite>,
    layout_778: Option<Rewrite>,
    ids: Option<Rewrite>,
}

#[derive(Clone, Copy)]
struct Outbound {
    wire: Option<u32>,
    ids: Option<Rewrite>,
    layout_777: Option<Rewrite>,
    layout_778: Option<Rewrite>,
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

    pub(crate) fn v777() -> &'static Hop {
        static HOP: OnceLock<Hop> = OnceLock::new();
        HOP.get_or_init(|| Hop::build(&V777))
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
        if spec.protocol < 777 {
            for &(name, rewrite) in LAYOUT_IN_777 {
                let slot = &mut inbound_rewrite[id(Direction::Clientbound, name) as usize];
                slot.layout_777 = Some(rewrite);
            }
        }
        for &(name, rewrite) in LAYOUT_IN_778 {
            if spec.protocol < 777
                && matches!(
                    name,
                    "move_entity_pos" | "move_entity_pos_rot" | "level_particles"
                )
            {
                continue;
            }
            let slot = &mut inbound_rewrite[id(Direction::Clientbound, name) as usize];
            slot.layout_778 = Some(rewrite);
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
        let mut outbound_lists: Vec<(&[(&str, &str, Rewrite)], usize)> = Vec::new();
        outbound_lists.push((spec.outbound, 0));
        if spec.protocol < 777 {
            outbound_lists.push((LAYOUT_OUT_777, 1));
        }
        outbound_lists.push((LAYOUT_OUT_778, 2));
        outbound_lists.push((spec.layout_out, 3));
        for (list, stage) in outbound_lists {
            for &(name, wire_name, rewrite) in list {
                let wire = old.id(Phase::Game, Direction::Serverbound, wire_name);
                let slot = outbound_rewrite[id(Direction::Serverbound, name) as usize]
                    .get_or_insert(Outbound {
                        wire,
                        ids: None,
                        layout_777: None,
                        layout_778: None,
                        layout: None,
                    });
                assert_eq!(slot.wire, wire, "{name} goes out under two names");
                let stage = match stage {
                    0 => &mut slot.ids,
                    1 => &mut slot.layout_777,
                    2 => &mut slot.layout_778,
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
                        .or_else(|| {
                            newer_name(name)
                                .and_then(|name| new.id(phase, Direction::Clientbound, name))
                        })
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
        assert!(
            old.count(Phase::Login, Direction::Serverbound)
                <= new.count(Phase::Login, Direction::Serverbound),
            "login serverbound grew past 26.4"
        );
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
            [
                stages.layout,
                stages.layout_777,
                stages.ids,
                stages.layout_778,
            ],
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
        stages: [Option<Rewrite>; 4],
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
                [out.layout_778, out.ids, out.layout_777, out.layout],
                body,
            ) {
                Rewritten::Body(body) => Some(body),
                Rewritten::Untouched => Some(Box::from(body)),
                Rewritten::Failed => None,
            };
            let layout =
                out.layout.is_some() || out.layout_777.is_some() || out.layout_778.is_some();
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
    let phase_key = match phase {
        ConnectionProtocol::Handshake => Phase::Handshake,
        ConnectionProtocol::Status => Phase::Status,
        ConnectionProtocol::Login => Phase::Login,
        ConnectionProtocol::Configuration => Phase::Configuration,
        ConnectionProtocol::Game => Phase::Game,
    };
    let dir = if way == "in" {
        Direction::Clientbound
    } else {
        Direction::Serverbound
    };
    let id = Reader::new(raw).varint().unwrap_or(-1);
    let name = u32::try_from(id)
        .ok()
        .and_then(|id| PacketTable::native().name_of(phase_key, dir, id))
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
            777 => Hop::v777(),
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
    match r.remaining() {
        0 => {
            let mut out = Vec::with_capacity(body.len() + 17);
            out.extend_from_slice(body);
            out.extend_from_slice(&[0; 16]);
            out.push(0);
            Some(out.into_boxed_slice())
        }
        16 => {
            let mut out = Vec::with_capacity(body.len() + 1);
            out.extend_from_slice(body);
            out.push(0);
            Some(out.into_boxed_slice())
        }
        17 => Some(body.into()),
        _ => None,
    }
}

fn skip_string(r: &mut Reader) -> Option<()> {
    let len = r.count()?;
    r.take(len)?;
    Some(())
}

fn transfer_778(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    skip_string(&mut r)?;
    r.varint()?;
    if r.remaining() != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(body.len() + 1);
    out.extend_from_slice(body);
    out.push(0);
    Some(out.into_boxed_slice())
}

const SOUND_EVENT_INTENTIONALLY_EMPTY_777: i32 = 1119;

fn is_intentionally_empty(ids: &Ids, wire_id: i32) -> bool {
    if ids.wire == 777 {
        wire_id == SOUND_EVENT_INTENTIONALLY_EMPTY_777
    } else {
        Remap::between(ids.wire, 777).and_then(|remap| remap.map(IdSpace::SoundEvent, wire_id))
            == Some(SOUND_EVENT_INTENTIONALLY_EMPTY_777)
    }
}

fn wire_intentionally_empty_holder(ids: &Ids) -> Option<i32> {
    if ids.wire == 777 {
        Some(SOUND_EVENT_INTENTIONALLY_EMPTY_777 + 1)
    } else {
        Remap::between(777, ids.wire)?
            .map(IdSpace::SoundEvent, SOUND_EVENT_INTENTIONALLY_EMPTY_777)
            .map(|id| id + 1)
    }
}

fn bare_sound_to_optional(ids: &Ids, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    let raw = r.varint()?;
    if raw == 0 {
        out.push(1);
        write_varint(out, 0);
        let name = r.count()?;
        write_varint(out, name as i32);
        out.extend_from_slice(r.take(name)?);
        if flag(r, out)? {
            out.extend_from_slice(r.take(4)?);
        }
        return Some(());
    }
    let id = raw.checked_sub(1)?;
    if is_intentionally_empty(ids, id) {
        out.push(0);
        return Some(());
    }
    out.push(1);
    write_varint(out, ids.to_native.map(IdSpace::SoundEvent, id)? + 1);
    Some(())
}

fn optional_sound_to_bare(ids: &Ids, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    if r.u8()? == 0 {
        write_varint(out, wire_intentionally_empty_holder(ids)?);
        return Some(());
    }
    sound_holder_way(ids, Way::Out, r, out)
}

const ONLINE_MODE: u8 = 0;

fn login(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    r.take(4 + 1)?;
    let levels = r.count()?;
    for _ in 0..levels {
        skip_string(&mut r)?;
    }
    for _ in 0..3 {
        r.varint()?;
    }
    r.take(3)?;
    r.varint()?;
    skip_string(&mut r)?;
    r.take(8 + 1 + 1 + 1 + 1)?;
    if r.u8()? != 0 {
        skip_string(&mut r)?;
        r.take(8)?;
    }
    r.varint()?;
    r.varint()?;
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
    probe.clear();
    write_varint(probe, native);
    let prefix = probe.len();
    probe.extend_from_slice(r.rest());
    let mut cursor = std::io::Cursor::new(&probe[..]);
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
        ParticleKind::CurrentDown if ids.wire < PROTOCOL_26_4 => {
            out.extend_from_slice(&0.5f32.to_be_bytes());
        }
        ParticleKind::BubbleColumnUp if ids.wire < PROTOCOL_26_4 => {
            out.extend_from_slice(&0.0f32.to_be_bytes());
        }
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
        let name = r.count()?;
        write_varint(out, name as i32);
        out.extend_from_slice(r.take(name)?);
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
        if matches!(way, Way::Out) && added_since_wire(ids, raw) {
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
        if matches!(way, Way::Out) && added_since_wire(ids, raw) {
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
    let n = if list {
        let n = r.count()?;
        write_varint(out, n as i32);
        n
    } else {
        1
    };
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
            let n = r.count()?;
            write_varint(out, n as i32);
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
            let n = r.count()?;
            write_varint(out, n as i32);
            for _ in 0..n {
                block_predicate(ids, way, r, out)?;
            }
        }
        DataComponentKind::TooltipDisplay => {
            match way {
                Way::In => {
                    out.push(1);
                    out.push(r.u8()?);
                }
                Way::Out => {
                    r.u8()?;
                    out.push(r.u8()?);
                }
            }
            let n = r.count()?;
            write_varint(out, n as i32);
            for _ in 0..n {
                write_varint(out, way.map(ids, IdSpace::DataComponentType, r.varint()?)?);
            }
        }
        _ => return resound(ids, way, kind, r, out),
    }
    Some(true)
}

fn equippable(ids: &Ids, way: Way, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    write_varint(out, r.varint()?);
    match way {
        Way::In => bare_sound_to_optional(ids, r, out)?,
        Way::Out => optional_sound_to_bare(ids, r, out)?,
    }
    for _ in 0..2 {
        if flag(r, out)? {
            identifier(r, out)?;
        }
    }
    if flag(r, out)? {
        copy_holder_set_remapped(ids, way, IdSpace::EntityType, r, out)?;
    }
    out.extend_from_slice(r.take(5)?);
    match way {
        Way::In => bare_sound_to_optional(ids, r, out)?,
        Way::Out => optional_sound_to_bare(ids, r, out)?,
    }
    Some(())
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
        DataComponentKind::Equippable => equippable(ids, way, r, out)?,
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
            match way {
                Way::In => bare_sound_to_optional(ids, r, out)?,
                Way::Out => optional_sound_to_bare(ids, r, out)?,
            }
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
    let mut cursor = std::io::Cursor::new(r.rest());
    let mut value = match T::azalea_read(&mut cursor) {
        Ok(value) => value,
        Err(e) => {
            trail::fail_decode(kind, &e);
            return None;
        }
    };
    edit(&mut value)?;
    value.azalea_write(out).ok()?;
    r.take(usize::try_from(cursor.position()).ok()?)?;
    Some(())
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
        let n = r.count()?;
        write_varint(out, n as i32);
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
    let partial = r.count()?;
    write_varint(out, partial as i32);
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

fn copy_holder_set_remapped(
    ids: &Ids,
    way: Way,
    space: IdSpace,
    r: &mut Reader,
    out: &mut Vec<u8>,
) -> Option<()> {
    let n = r.varint()?;
    write_varint(out, n);
    if n == 0 {
        return identifier(r, out);
    }
    for _ in 1..n {
        write_varint(out, way.map(ids, space, r.varint()?)?);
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
                let count = r.count()?;
                write_varint(&mut out, count as i32);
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
        let count = r.count()?;
        write_varint(&mut out, count as i32);
        count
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

    let sets = r.count()?;
    write_varint(&mut out, sets as i32);
    for _ in 0..sets {
        identifier(&mut r, &mut out)?;
        let items = r.count()?;
        write_varint(&mut out, items as i32);
        for _ in 0..items {
            item(ids, &mut r, &mut out)?;
        }
    }

    let entries = r.count()?;
    write_varint(&mut out, entries as i32);
    for _ in 0..entries {
        ingredient(ids, &mut r, &mut out)?;
        slot_display(ids, &mut r, &mut out)?;
    }

    (r.remaining() == 0).then(|| out.into_boxed_slice())
}

fn identifier(r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    let len = r.count()?;
    write_varint(out, len as i32);
    out.extend_from_slice(r.take(len)?);
    Some(())
}

fn item(ids: &Ids, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    let id = Way::In.map(ids, IdSpace::Item, r.varint()?)?;
    write_varint(out, id);
    Some(())
}

fn ingredient(ids: &Ids, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    let size = r.count()?;
    write_varint(out, size as i32);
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
            if ids.wire >= 777 {
                ingredient(ids, r, out)?;
            } else {
                write_varint(out, 0);
                identifier(r, out)?;
            }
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
            let count = r.count()?;
            write_varint(out, count as i32);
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
    let added = r.count()?;
    write_varint(&mut out, added as i32);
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
        let groups = r.count()?;
        write_varint(&mut out, groups as i32);
        for _ in 0..groups {
            let names = r.count()?;
            write_varint(&mut out, names as i32);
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
    let entries = r.count()?;
    write_varint(&mut out, entries as i32);
    for _ in 0..entries {
        write_varint(&mut out, r.varint()?);
        recipe_display(ids, &mut r, &mut out)?;
        write_varint(&mut out, r.varint()?);
        write_varint(&mut out, r.varint()?);
        if flag(&mut r, &mut out)? {
            let n = r.count()?;
            write_varint(&mut out, n as i32);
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
    let n = r.count()?;
    write_varint(out, n as i32);
    slot_displays(ids, n, r, out)
}

fn merchant_offers(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let mut out = Vec::with_capacity(body.len() + 16);
    write_varint(&mut out, r.varint()?);
    let offers = r.count()?;
    write_varint(&mut out, offers as i32);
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
    let added = r.count()?;
    write_varint(out, added as i32);
    for _ in 0..added {
        back(ids, IdSpace::DataComponentType, r.varint()?, out, &mut ok);
        out.extend_from_slice(r.take(4)?);
    }
    let removed = r.count()?;
    write_varint(out, removed as i32);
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
    let registries = r.count()?;
    write_varint(&mut out, registries as i32);
    let mut moved = Vec::new();
    for _ in 0..registries {
        let at = r.pos();
        let len = r.count()?;
        let name = std::str::from_utf8(r.take(len)?).ok()?;
        out.extend_from_slice(r.slice_from(at));
        let space = IdSpace::of_registry(name.strip_prefix("minecraft:").unwrap_or(name));
        let tags = r.count()?;
        write_varint(&mut out, tags as i32);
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

fn level_particles_778(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let mut out = Vec::with_capacity(body.len());
    if ids.wire == 777 {
        particle(ids, &mut r, &mut out, &mut Vec::new())?;
    } else {
        let id = r.varint()?;
        write_varint(&mut out, id);
        copy_payload(&mut r, &mut out, &mut Vec::new(), id, |cursor| {
            azalea::entity::particle::Particle::azalea_read(cursor).is_ok()
        })?;
    }
    out.extend_from_slice(r.rest());
    Some(out.into_boxed_slice())
}

fn explode_778(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let mut out = Vec::with_capacity(body.len() + 2);
    out.extend_from_slice(r.take(3 * 8 + 4 + 4)?);
    if r.u8()? != 0 {
        let knockback = r.take(3 * 8)?;
        let mut stash = None;
        if ids.wire < PROTOCOL_26_4 {
            let mut components = [0.0; 3];
            for index in 0..3 {
                components[index] =
                    f64::from_be_bytes(knockback[index * 8..(index + 1) * 8].try_into().ok()?);
            }
            stash = Some(components);
        }
        *EXPLOSION_KNOCKBACK
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = stash;
    } else {
        *EXPLOSION_KNOCKBACK
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
    }

    let silent = ids.wire == 777 && body.last() == Some(&0);
    let mut probe = Vec::new();
    out.push(1);
    particle(ids, &mut r, &mut out, &mut probe)?;
    if silent {
        bare_sound_to_optional(ids, &mut r, &mut Vec::new())?;
        out.push(0);
    } else {
        bare_sound_to_optional(ids, &mut r, &mut out)?;
    }

    let count = r.count()?;
    write_varint(&mut out, count as i32);
    for _ in 0..count {
        particle(ids, &mut r, &mut out, &mut probe)?;
        out.extend_from_slice(r.take(4 + 4)?);
        write_varint(&mut out, r.varint()?);
    }
    if ids.wire == 777 {
        r.take(1)?;
    }
    (r.remaining() == 0).then(|| out.into_boxed_slice())
}

fn open_screen(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let mut out = Vec::with_capacity(body.len() + 1);
    write_varint(&mut out, r.varint()?);
    write_varint(&mut out, Way::In.map(ids, IdSpace::Menu, r.varint()?)?);
    out.extend_from_slice(r.rest());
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
    let n = r.count()?;
    write_varint(&mut out, n as i32);
    for _ in 0..n {
        write_varint(&mut out, Way::In.map(ids, IdSpace::Attribute, r.varint()?)?);
        out.extend_from_slice(r.take(8)?);
        let modifiers = r.count()?;
        write_varint(&mut out, modifiers as i32);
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
const SECTION_BIOMES_778: usize = 4096;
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
    light_data(ids.wire >= 777, &mut r, &mut light)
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
    BadIndex(u64),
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
            Bail::BadIndex(index) => {
                write!(f, "a container indexed past its palette at {index}")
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
        let biome_size = if ids.wire < PROTOCOL_26_4 {
            SECTION_BIOMES
        } else {
            SECTION_BIOMES_778
        };
        if let Err(bail) = container(
            ids,
            &mut r,
            &mut out,
            biome_size,
            SECTION_BIOMES_778,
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
    out_size: usize,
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
    let mut palette_len: Option<usize> = None;
    if bits <= indirect_max {
        let entries = r.count().ok_or(Bail::Short)?;
        palette_len = Some(entries);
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
    } else if out_size != size {
        let mask = (1u64 << bits) - 1;
        let mut values: Vec<u64> = Vec::with_capacity(size);
        for (i, word) in packed.chunks_exact(8).enumerate() {
            let word = u64::from_be_bytes(word.try_into().map_err(|_| Bail::Short)?);
            for slot in 0..per_long {
                if i * per_long + slot >= size {
                    break;
                }
                values.push((word >> (slot * usize::from(bits))) & mask);
            }
        }
        if bits <= indirect_max {
            if let Some(len) = palette_len {
                if let Some(&bad) = values.iter().find(|&&value| value >= len as u64) {
                    return Err(Bail::BadIndex(bad));
                }
            }
            pack_expanded_cells(out, &values, out_size, bits);
        } else {
            let mut palette: Vec<u64> = Vec::new();
            for value in &values {
                if !palette.contains(value) {
                    palette.push(*value);
                }
            }
            let bits_at = out.len() - 1;
            if palette.len() == 1 {
                out[bits_at] = 0;
                let mut one = Vec::new();
                write_varint(
                    &mut one,
                    i32::try_from(palette[0]).map_err(|_| Bail::Short)?,
                );
                out.splice(bits_at + 1..bits_at + 1, one).for_each(drop);
            } else {
                let new_bits = (32 - (palette.len() as u32 - 1).leading_zeros()) as u8;
                out[bits_at] = new_bits;
                let mut head = Vec::new();
                write_varint(&mut head, palette.len() as i32);
                for value in &palette {
                    write_varint(&mut head, i32::try_from(*value).map_err(|_| Bail::Short)?);
                }
                out.splice(bits_at + 1..bits_at + 1, head).for_each(drop);
                let indices: Vec<u64> = values
                    .iter()
                    .map(|value| palette.iter().position(|p| p == value).unwrap() as u64)
                    .collect();
                pack_expanded_cells(out, &indices, out_size, new_bits);
            }
        }
    } else {
        out.extend_from_slice(packed);
    }
    Ok(())
}

fn pack_expanded_cells(out: &mut Vec<u8>, source: &[u64], out_size: usize, bits: u8) {
    let per_long = 64 / usize::from(bits);
    let mut word = 0u64;
    let mut filled = 0usize;
    for index in 0..out_size {
        let (x, z, y) = (index & 15, (index >> 4) & 15, (index >> 8) & 15);
        let value = source[((y / 4) * 4 + z / 4) * 4 + x / 4];
        word |= value << (filled * usize::from(bits));
        filled += 1;
        if filled == per_long {
            out.extend_from_slice(&word.to_be_bytes());
            word = 0;
            filled = 0;
        }
    }
    if filled > 0 {
        out.extend_from_slice(&word.to_be_bytes());
    }
}

fn chunks_biomes_778(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let mut out = Vec::with_capacity(body.len() + 16);
    let chunks = r.count()?;
    write_varint(&mut out, chunks as i32);
    for _ in 0..chunks {
        out.extend_from_slice(r.take(8)?);
        let len = r.count()?;
        let blob = r.take(len)?;
        let mut br = Reader::new(blob);
        let mut bout = Vec::with_capacity(blob.len() + 16);
        while br.remaining() > 0 {
            if container(
                ids,
                &mut br,
                &mut bout,
                SECTION_BIOMES,
                SECTION_BIOMES_778,
                BIOMES_INDIRECT_MAX,
                Widths::Biomes(<Biome as PalletedContainerKind>::storage_bits),
            )
            .is_err()
            {
                trail::fail(trail::Why::Shape("a biome container did not expand"));
                return None;
            }
        }
        write_varint(&mut out, i32::try_from(bout.len()).ok()?);
        out.extend_from_slice(&bout);
    }
    (r.remaining() == 0).then(|| out.into_boxed_slice())
}

fn move_entity_pos(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    moved_entity(body, false)
}

fn move_entity_pos_rot(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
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

fn move_entity_rot(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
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

fn entity_position_sync(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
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

fn move_entity_pos_778(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    moved_entity_778(body, false)
}

fn move_entity_pos_rot_778(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    moved_entity_778(body, true)
}

fn moved_entity_778(body: &[u8], rotation: bool) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    r.varint()?;
    let mut out = Vec::with_capacity(body.len() + 1);
    out.extend_from_slice(r.slice_from(0));
    let properties = r.varint()?;
    if properties < 0 {
        return None;
    }
    write_varint(&mut out, properties);
    let steps = usize::try_from(properties >> 1).ok()?;
    let delta_start = r.pos();
    if steps == 0 {
        r.take(6)?;
    } else {
        for _ in 0..steps {
            r.varint()?;
            r.take(6)?;
        }
        out.push(0);
    }
    out.extend_from_slice(&body[delta_start..r.pos()]);
    if rotation {
        out.extend_from_slice(r.take(2)?);
    }
    (r.remaining() == 0).then(|| out.into_boxed_slice())
}

fn entity_position_sync_778(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    r.varint()?;
    let mut out = Vec::with_capacity(body.len() + 5);
    out.extend_from_slice(r.slice_from(0));
    let path_type = r.varint()?;
    write_varint(&mut out, path_type);
    match path_type {
        0 => out.extend_from_slice(r.take(24)?),
        1 => {
            let steps = r.count()?;
            write_varint(&mut out, steps as i32);
            for _ in 0..steps {
                out.extend_from_slice(r.take(24)?);
                write_varint(&mut out, r.varint()?);
            }
            out.push(0);
        }
        _ => return None,
    }
    let rotation = r.take(8)?;
    out.extend_from_slice(rotation);
    out.extend_from_slice(&0f32.to_be_bytes());
    out.push(r.u8()?);
    (r.remaining() == 0).then(|| out.into_boxed_slice())
}

fn light_update(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    r.varint()?;
    r.varint()?;
    let mut out = Vec::with_capacity(body.len());
    out.extend_from_slice(r.slice_from(0));
    light_data(ids.wire >= 777, &mut r, &mut out)?;
    Some(out.into_boxed_slice())
}

fn light_data(byte_array: bool, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    for _ in 0..4 {
        bit_set(byte_array, r, out)?;
    }
    out.extend_from_slice(r.rest());
    Some(())
}

fn bit_set(byte_array: bool, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    if byte_array {
        let bytes = r.count()?;
        let data = r.take(bytes)?;
        write_varint(
            out,
            i32::try_from(bytes).ok()?,
        );
        out.extend_from_slice(data);
        return Some(());
    }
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

fn player_chat(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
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
        bit_set(ids.wire >= 777, &mut r, &mut out)?;
    }
    out.extend_from_slice(r.rest());
    Some(out.into_boxed_slice())
}

fn previous_game_type_at(r: &mut Reader) -> Option<usize> {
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

fn login_777(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    r.take(4 + 1)?;
    let levels = r.count()?;
    for _ in 0..levels {
        skip_string(&mut r)?;
    }
    for _ in 0..3 {
        r.varint()?;
    }
    r.take(3)?;
    let at = previous_game_type_at(&mut r)?;
    r.take(2)?;
    if r.remaining() != 0 {
        return None;
    }
    with_previous_game_type(body, at)
}

fn respawn(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let at = previous_game_type_at(&mut r)?;
    r.u8()?;
    if r.remaining() != 0 {
        return None;
    }
    with_previous_game_type(body, at)
}

pub(crate) static EXPLOSION_KNOCKBACK: std::sync::Mutex<Option<[f64; 3]>> =
    std::sync::Mutex::new(None);

pub(crate) fn take_explosion_knockback() -> Option<[f64; 3]> {
    EXPLOSION_KNOCKBACK
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
}

pub(crate) static WIRE_SEED: AtomicI64 = AtomicI64::new(0);

pub(crate) fn wire_seed() -> Option<i64> {
    match WIRE_SEED.load(Ordering::Relaxed) {
        0 => None,
        seed => Some(seed),
    }
}

fn spawn_info_778(ids: &Ids, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    write_varint(out, r.varint()?);
    identifier(r, out)?;
    let seed = r.take(8)?;
    if ids.wire < PROTOCOL_26_4 {
        WIRE_SEED.store(i64::from_be_bytes(seed.try_into().ok()?), Ordering::Relaxed);
    }
    out.push(r.u8()?);
    out.push(r.u8()?);
    r.u8()?;
    out.push(r.u8()?);
    if flag(r, out)? {
        identifier(r, out)?;
        out.extend_from_slice(r.take(8)?);
    }
    write_varint(out, r.varint()?);
    write_varint(out, r.varint()?);
    Some(())
}

fn login_778(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    r.take(4 + 1)?;
    let levels = r.count()?;
    for _ in 0..levels {
        skip_string(&mut r)?;
    }
    for _ in 0..3 {
        r.varint()?;
    }
    r.take(3)?;
    let mut out = Vec::with_capacity(body.len());
    out.extend_from_slice(r.slice_from(0));
    spawn_info_778(ids, &mut r, &mut out)?;
    out.extend_from_slice(r.take(2)?);
    (r.remaining() == 0).then(|| out.into_boxed_slice())
}

fn respawn_778(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let mut out = Vec::with_capacity(body.len());
    spawn_info_778(ids, &mut r, &mut out)?;
    out.extend_from_slice(r.take(1)?);
    (r.remaining() == 0).then(|| out.into_boxed_slice())
}

const ANIMATE_SWING_MAIN: u8 = 0;
const ANIMATE_WAKE_UP: u8 = 2;
const ANIMATE_SWING_OFF: u8 = 3;
const ANIMATE_CRIT: u8 = 4;
const ANIMATE_MAGIC_CRIT: u8 = 5;

const SWING_WHACK: i32 = 1;
const SWING_DEFAULT_TICKS: i32 = 6;

fn animate(swing_animation: u32, body: &[u8]) -> Option<(Option<u32>, Box<[u8]>)> {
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

fn commands_778(ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let mut out = Vec::with_capacity(body.len());
    let nodes = r.count()?;
    write_varint(&mut out, nodes as i32);
    for _ in 0..nodes {
        let flags = r.u8()?;
        out.push(flags);
        let children = r.count()?;
        write_varint(&mut out, children as i32);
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
                command_argument_778(ids, &mut r, &mut out)?;
                if flags & 0x10 != 0 {
                    command_suggestion_778(&mut r, &mut out)?;
                }
            }
            _ => {}
        }
    }
    write_varint(&mut out, r.varint()?);
    (r.remaining() == 0).then(|| out.into_boxed_slice())
}

fn command_suggestion_778(r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    let len = r.count()?;
    let text = std::str::from_utf8(r.take(len)?).ok()?;
    let path = text.rsplit(':').next()?;
    let kind: i32 = match path {
        "ask_server" => 0,
        "available_sounds" => 1,
        "summonable_entities" => 2,
        "post_effects" => 3,
        _ => 0,
    };
    write_varint(out, kind);
    Some(())
}

fn command_bounds(r: &mut Reader, out: &mut Vec<u8>, width: usize) -> Option<()> {
    let flags = r.u8()?;
    out.push(flags);
    if flags & 1 != 0 {
        out.extend_from_slice(r.take(width)?);
    }
    if flags & 2 != 0 {
        out.extend_from_slice(r.take(width)?);
    }
    Some(())
}

const OLD_TO_778: [i32; 62] = [
    4, 15, 11, 24, 29, -1, 12, 18, 1, 5, 61, 60, 3, 2, 28, 25, 55, 22, 6, 51, 33, 34, 36, 35, 37,
    38, 39, 40, 0, 47, 49, 48, 53, 54, 26, 27, 44, 17, 13, 23, 16, 10, 19, 58, 45, 45, 43, 43, 46,
    56, 57, 21, 32, 31, 30, 7, 8, 50, 9, 14, 52, 59,
];

fn command_argument_778(ids: &Ids, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    let raw = r.varint()?;
    let kind = if ids.wire == 777 {
        match raw {
            0..=61 => raw,
            _ => {
                trail::fail(trail::Why::Shape("an argument type 26.3 does not have"));
                return None;
            }
        }
    } else {
        match raw {
            0..=54 => raw,
            55 => 58,
            56 => 61,
            _ => {
                trail::fail(trail::Why::Shape("an argument type 26.2 does not have"));
                return None;
            }
        }
    };
    if kind == 5 {
        return match r.varint()? {
            0 => {
                write_varint(out, 62);
                Some(())
            }
            1 => {
                write_varint(out, 42);
                Some(())
            }
            2 => {
                write_varint(out, 20);
                Some(())
            }
            _ => None,
        };
    }
    write_varint(out, OLD_TO_778[kind as usize]);
    match kind {
        1 => command_bounds(r, out, 4),
        2 => command_bounds(r, out, 8),
        3 => command_bounds(r, out, 4),
        4 => command_bounds(r, out, 8),
        6 | 31 => {
            out.push(r.u8()?);
            Some(())
        }
        10 | 11 => {
            out.push(1);
            Some(())
        }
        43 => {
            out.push(1);
            out.extend_from_slice(r.take(4)?);
            Some(())
        }
        44..=48 => identifier(r, out),
        52..=57 => {
            write_varint(out, 0);
            Some(())
        }
        _ => Some(()),
    }
}

fn map_color(ids: &Ids) -> Option<i32> {
    const MAP_COLOR_776: i32 = 45;
    if ids.wire == 776 {
        return Some(MAP_COLOR_776);
    }
    Remap::between(776, ids.wire)?.map(IdSpace::DataComponentType, MAP_COLOR_776)
}

fn added_since_wire(ids: &Ids, native: i32) -> bool {
    Remap::between(NATIVE.protocol, ids.wire).is_some_and(|back| {
        (0..back.source_len(IdSpace::DataComponentType)).contains(&native)
            && back.map(IdSpace::DataComponentType, native).is_none()
    })
}

fn copy_value<T: AzBuf>(kind: DataComponentKind, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    let mut cursor = std::io::Cursor::new(r.rest());
    if let Err(e) = T::azalea_read(&mut cursor) {
        trail::fail_decode(kind, &e);
        return None;
    }
    out.extend_from_slice(r.take(usize::try_from(cursor.position()).ok()?)?);
    Some(())
}

fn instrument(ids: &Ids, way: Way, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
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

fn consume_effects(ids: &Ids, way: Way, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    let n = r.count()?;
    write_varint(out, n as i32);
    let mut probe = Vec::new();
    for _ in 0..n {
        let kind = r.varint()?;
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
            _ => copy_payload(r, out, &mut probe, kind, |cursor| {
                azalea_inventory::item::consume_effect::ConsumeEffect::azalea_read(cursor).is_ok()
            })?,
        }
    }
    Some(())
}

fn pot_decorations(ids: &Ids, way: Way, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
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
            let mut cursor = std::io::Cursor::new(r.rest());
            let value = match azalea_inventory::components::PotDecorations::azalea_read(&mut cursor)
            {
                Ok(value) => value,
                Err(e) => {
                    trail::fail_decode(DataComponentKind::PotDecorations, &e);
                    return None;
                }
            };
            r.take(usize::try_from(cursor.position()).ok()?)?;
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

fn trim_material(way: Way, r: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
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

fn registry_data(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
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

fn accept_teleportation(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    r.varint()?;
    Some(Box::from(r.slice_from(0)))
}

fn punch(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    body.is_empty().then(|| Box::from([0u8]))
}

pub(crate) fn legacy_swing(off_hand: bool) -> Option<Box<[u8]>> {
    let id = PacketTable::for_protocol(super::session())?.id(
        Phase::Game,
        Direction::Serverbound,
        "swing",
    )?;
    Some(frame(id, &[u8::from(off_hand)]))
}

const ACTION_CHANGE_DESTROY_DIRECTION: i32 = 1;

fn player_action_778(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    let action = r.varint()?;
    let action = match action {
        7 => return Some(Box::default()),
        8 => 7,
        9 => 8,
        a => a,
    };
    let mut out = Vec::with_capacity(body.len());
    write_varint(&mut out, action);
    out.extend_from_slice(r.rest());
    Some(out.into_boxed_slice())
}

fn player_action(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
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

fn debug_entity_value_778(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
    let mut r = Reader::new(body);
    r.varint()?;
    if r.varint()? == 5 && r.u8()? != 0 {
        let mut out = Vec::with_capacity(body.len() + 1);
        out.extend_from_slice(body);
        out.push(0);
        return Some(out.into_boxed_slice());
    }
    Some(body.into())
}

fn sign_update(_ids: &Ids, body: &[u8]) -> Option<Box<[u8]>> {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn hop() -> &'static Hop {
        Hop::v774()
    }

    fn ids() -> &'static Ids {
        &hop().ids
    }

    fn hop775() -> &'static Hop {
        Hop::v775()
    }

    fn ids775() -> &'static Ids {
        &hop775().ids
    }

    fn native_id(dir: Direction, name: &str) -> u32 {
        PacketTable::native()
            .id(Phase::Game, dir, name)
            .unwrap_or_else(|| panic!("{} has {name}", NATIVE.name))
    }

    fn native_serverbound(name: &str) -> u32 {
        native_id(Direction::Serverbound, name)
    }

    fn framed(id: u32, body: &[u8]) -> Box<[u8]> {
        frame(id, body)
    }

    #[test]
    fn every_inbound_id_lands_on_the_same_name() {
        for (h, protocol) in [
            (hop(), 774),
            (hop775(), 775),
            (Hop::v776(), 776),
            (Hop::v777(), 777),
        ] {
            let old = PacketTable::for_protocol(protocol).unwrap();
            let new = PacketTable::native();
            for wire in 0..old.count(Phase::Game, Direction::Clientbound) {
                let name = old
                    .name_of(Phase::Game, Direction::Clientbound, wire as u32)
                    .unwrap();
                let native = h.inbound_game[wire];
                assert_eq!(
                    new.name_of(Phase::Game, Direction::Clientbound, native),
                    Some(name),
                    "{protocol} clientbound {wire} ({name}) landed wrong"
                );
            }
        }
    }

    fn suppressed(h: &Hop, protocol: i32) -> Vec<&'static str> {
        let old = PacketTable::for_protocol(protocol).unwrap();
        let new = PacketTable::native();
        let mut suppressed = Vec::new();
        for native in 0..new.count(Phase::Game, Direction::Serverbound) {
            let name = new
                .name_of(Phase::Game, Direction::Serverbound, native as u32)
                .unwrap();
            match h.outbound_game[native] {
                Some(wire) => {
                    let landed = old.name_of(Phase::Game, Direction::Serverbound, wire);
                    assert!(
                        landed == Some(name) || landed == older_name(name),
                        "{protocol}: {name} landed on {landed:?}"
                    );
                }
                None => suppressed.push(name),
            }
        }
        suppressed.sort_unstable();
        suppressed
    }

    #[test]
    fn every_outbound_id_lands_on_the_same_name_or_is_suppressed() {
        assert_eq!(
            suppressed(hop(), 774),
            ["attack", "punch", "set_game_rule", "spectator_action"],
            "774 has no packet of any of these names"
        );
        assert_eq!(suppressed(hop775(), 775), ["punch"]);
        assert_eq!(suppressed(Hop::v776(), 776), ["punch"]);
        assert_eq!(suppressed(Hop::v777(), 777), [] as [&str; 0]);
    }

    #[test]
    fn a_renamed_packet_lands_on_its_older_name() {
        let native = native_serverbound("spectator_action") as usize;
        let wire = hop775().outbound_game[native].expect("775 has it under its old name");
        assert_eq!(
            PacketTable::v26_1_1().name_of(Phase::Game, Direction::Serverbound, wire),
            Some("spectate_entity")
        );
        assert_eq!(newer_name("spectate_entity"), Some("spectator_action"));
        assert_eq!(older_name("attack"), None);
    }

    #[test]
    fn attack_is_rewritten_rather_than_suppressed() {
        let h = hop();
        let mut frame = Vec::new();
        write_varint(&mut frame, native_serverbound("attack") as i32);
        write_varint(&mut frame, 99);
        let out = h.outbound(ConnectionProtocol::Game, frame.into_boxed_slice());
        assert!(!out.is_empty(), "attacking must reach the server");

        let old = PacketTable::v1_21_11();
        let mut r = Reader::new(&out);
        assert_eq!(
            old.name_of(
                Phase::Game,
                Direction::Serverbound,
                r.varint().unwrap() as u32
            ),
            Some("interact")
        );
        assert_eq!(r.varint(), Some(99));
        assert_eq!(r.varint(), Some(ACTION_ATTACK));
    }

    #[test]
    fn a_packet_774_never_had_is_dropped() {
        let h = hop();
        for name in ["set_game_rule", "spectator_action"] {
            let id = native_serverbound(name);
            let mut frame = Vec::new();
            write_varint(&mut frame, id as i32);
            frame.push(0);
            assert!(
                h.outbound(ConnectionProtocol::Game, frame.into_boxed_slice())
                    .is_empty(),
                "{name} has no 774 id and must not be sent at someone else's"
            );
        }
    }

    #[test]
    fn the_other_phases_pass_through_where_ids_agree() {
        let h = hop();
        for phase in [
            ConnectionProtocol::Handshake,
            ConnectionProtocol::Status,
            ConnectionProtocol::Login,
            ConnectionProtocol::Configuration,
        ] {
            let raw: Box<[u8]> = Box::new([0x03, 0xAA, 0xBB]);
            assert_eq!(&*h.inbound(phase, raw.clone()), &*raw);
            assert_eq!(&*h.outbound(phase, raw.clone()), &*raw);
        }
    }

    #[test]
    fn a_truncated_frame_is_passed_through_untouched() {
        let h = hop();
        for raw in [vec![], vec![0x80], vec![0xFF, 0xFF]] {
            let raw: Box<[u8]> = raw.into_boxed_slice();
            assert_eq!(&*h.inbound(ConnectionProtocol::Game, raw.clone()), &*raw);
        }
    }

    #[test]
    fn set_time_becomes_a_one_entry_clock_map() {
        let mut body = Vec::new();
        body.extend_from_slice(&1234u64.to_be_bytes());
        body.extend_from_slice(&600u64.to_be_bytes());
        body.push(1);
        let out = set_time(ids(), &body).expect("17 bytes is a whole packet");

        let mut r = Reader::new(&out);
        assert_eq!(r.u64(), Some(1234));
        assert_eq!(r.count(), Some(1), "exactly one clock, for the fallback");
        assert_eq!(r.varint(), Some(0));
        assert_eq!(r.varint(), Some(600), "day time became total ticks");
        assert_eq!(r.take(4), Some(&0f32.to_be_bytes()[..]));
        assert_eq!(r.take(4), Some(&1f32.to_be_bytes()[..]));
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn a_frozen_day_time_becomes_a_rate_of_zero() {
        let mut body = Vec::new();
        body.extend_from_slice(&0u64.to_be_bytes());
        body.extend_from_slice(&18000u64.to_be_bytes());
        body.push(0);
        let out = set_time(ids(), &body).unwrap();
        let mut r = Reader::new(&out);
        r.u64();
        r.count();
        r.varint();
        assert_eq!(r.varint(), Some(18000));
        r.take(4);
        assert_eq!(r.take(4), Some(&0f32.to_be_bytes()[..]));
    }

    #[test]
    fn a_short_set_time_does_not_rewrite() {
        assert!(set_time(ids(), &[0u8; 16]).is_none());
    }

    #[test]
    fn attack_becomes_an_interact_action() {
        let mut body = Vec::new();
        write_varint(&mut body, 42);
        let out = interact(&body, true).unwrap();
        let mut r = Reader::new(&out);
        assert_eq!(r.varint(), Some(42));
        assert_eq!(r.varint(), Some(ACTION_ATTACK));
        assert_eq!(r.u8(), Some(0), "no player_input has said shift");
        assert_eq!(r.remaining(), 0);
    }

    fn sent_774(t: &mut Translator, name: &str, body: &[u8]) -> Vec<u8> {
        use azalea::connection::PacketTranslator as _;
        let out = t.outbound(
            ConnectionProtocol::Game,
            framed(native_serverbound(name), body),
        );
        let mut r = Reader::new(&out);
        let id = r.varint().expect("a frame") as u32;
        assert_eq!(
            PacketTable::v1_21_11().name_of(Phase::Game, Direction::Serverbound, id),
            Some("interact")
        );
        r.rest().to_vec()
    }

    #[test]
    fn a_774_attack_carries_the_sneak_state() {
        use azalea::connection::PacketTranslator as _;
        let mut t = Translator::for_protocol(774).unwrap();
        let input = native_serverbound("player_input");
        let mut entity = Vec::new();
        write_varint(&mut entity, 42);

        let _ = t.outbound(ConnectionProtocol::Game, framed(input, &[1 | INPUT_SHIFT]));
        let mut want = entity.clone();
        write_varint(&mut want, ACTION_ATTACK);
        want.push(1);
        assert_eq!(sent_774(&mut t, "attack", &entity), want);

        let _ = t.outbound(ConnectionProtocol::Game, framed(input, &[1]));
        *want.last_mut().unwrap() = 0;
        assert_eq!(sent_774(&mut t, "attack", &entity), want);
    }

    #[test]
    fn interact_keeps_the_hand_and_drops_the_location() {
        for location in [
            vec![0x00],
            vec![0x01, 0x02, 0xAA, 0xBB, 0xCC, 0xDD],
            vec![0x05, 0x02, 0xAA, 0xBB, 0xCC, 0xDD, 0x81, 0x01],
        ] {
            let mut body = Vec::new();
            write_varint(&mut body, 7);
            write_varint(&mut body, 1);
            body.extend_from_slice(&location);
            body.push(1);
            let out = interact(&body, false)
                .unwrap_or_else(|| panic!("location {location:?} was not skipped"));
            let mut r = Reader::new(&out);
            assert_eq!(r.varint(), Some(7));
            assert_eq!(r.varint(), Some(ACTION_INTERACT));
            assert_eq!(r.varint(), Some(1), "off hand survived");
            assert_eq!(r.u8(), Some(1), "sneaking survived");
            assert_eq!(r.remaining(), 0);
        }
    }

    #[test]
    fn a_774_armour_stand_is_interacted_at() {
        use azalea_core::delta::LpVec3;
        use azalea_core::position::Vec3;

        let _hint = NAME_TAG_HINT.lock().unwrap_or_else(|e| e.into_inner());
        note_held_name_tag(false, false);
        note_held_name_tag(true, false);
        let mut t = with_a_stand();

        let location = LpVec3::from_vec3(Vec3 {
            x: 0.25,
            y: 1.5,
            z: -0.125,
        });
        let interact_on = |entity: i32| {
            let mut body = Vec::new();
            write_varint(&mut body, entity);
            write_varint(&mut body, 1);
            body.extend(encoded(&location));
            body.push(1);
            body
        };

        let out = sent_774(&mut t, "interact", &interact_on(11));
        let mut r = Reader::new(&out);
        assert_eq!(r.varint(), Some(11));
        assert_eq!(r.varint(), Some(ACTION_INTERACT_AT));
        let at = location.to_vec3();
        for (decoded, sent) in [(at.x, 0.25), (at.y, 1.5), (at.z, -0.125)] {
            let got = f32::from_be_bytes(r.take(4).unwrap().try_into().unwrap());
            assert_eq!(got, decoded as f32);
            assert!(
                (f64::from(got) - sent).abs() < 1e-3,
                "{got} is not near {sent}"
            );
        }
        assert_eq!(r.varint(), Some(1), "the hand follows the location");
        assert_eq!(
            r.u8(),
            Some(1),
            "the interact's own flag, not the tracked one"
        );
        assert_eq!(r.remaining(), 0);

        let mut want = Vec::new();
        for v in [12, ACTION_INTERACT, 1] {
            write_varint(&mut want, v);
        }
        want.push(1);
        assert_eq!(sent_774(&mut t, "interact", &interact_on(12)), want);
    }

    static NAME_TAG_HINT: std::sync::Mutex<()> = std::sync::Mutex::new(());

    static WIRE_SEED_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    static EXPLOSION_KNOCKBACK_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn with_a_stand() -> Translator {
        use azalea::connection::PacketTranslator as _;

        let mut t = Translator::for_protocol(774).unwrap();
        let add_entity = PacketTable::v1_21_11()
            .id(Phase::Game, Direction::Clientbound, "add_entity")
            .unwrap();
        let stand_774 = ids()
            .from_native
            .map(IdSpace::EntityType, EntityKind::ArmorStand.to_u32() as i32)
            .expect("774 has armor_stand");
        let _ = t.inbound(
            ConnectionProtocol::Game,
            framed(add_entity, &add_entity_bytes(stand_774, 0)),
        );
        t
    }

    #[test]
    fn a_774_armour_stand_is_named_through_interact() {
        use azalea_core::delta::LpVec3;
        use azalea_core::position::Vec3;

        let _hint = NAME_TAG_HINT.lock().unwrap_or_else(|e| e.into_inner());
        let mut t = with_a_stand();
        let location = LpVec3::from_vec3(Vec3 {
            x: 0.25,
            y: 1.5,
            z: -0.125,
        });
        let mut main_hand = Vec::new();
        write_varint(&mut main_hand, 11);
        write_varint(&mut main_hand, 0);
        main_hand.extend(encoded(&location));
        main_hand.push(0);
        let action = |out: &[u8]| {
            let mut r = Reader::new(out);
            assert_eq!(r.varint(), Some(11));
            r.varint()
        };

        note_held_name_tag(false, true);
        note_held_name_tag(true, false);
        let mut want = Vec::new();
        for v in [11, ACTION_INTERACT, 0] {
            write_varint(&mut want, v);
        }
        want.push(0);
        assert_eq!(sent_774(&mut t, "interact", &main_hand), want);

        note_held_name_tag(false, false);
        assert_eq!(
            action(sent_774(&mut t, "interact", &main_hand).as_slice()),
            Some(ACTION_INTERACT_AT)
        );

        note_held_name_tag(true, true);
        assert_eq!(
            action(sent_774(&mut t, "interact", &main_hand).as_slice()),
            Some(ACTION_INTERACT_AT)
        );

        note_held_name_tag(true, false);
    }

    const BELOW_FIRST_RUN: i32 = 100;
    const FIRST_RUN: i32 = 1381;
    const SECOND_RUN: i32 = 2500;
    const LAST_RUN: i32 = 20000;

    fn moved(id: i32) -> i32 {
        state(ids(), id).unwrap_or_else(|| panic!("774 state {id} does not map"))
    }

    fn container_bytes(bits: u8, palette: &[i32], packed: &[u64]) -> Vec<u8> {
        let mut out = vec![bits];
        if bits == 0 {
            write_varint(&mut out, palette[0]);
            return out;
        }
        if !palette.is_empty() {
            write_varint(&mut out, palette.len() as i32);
            for id in palette {
                write_varint(&mut out, *id);
            }
        }
        for word in packed {
            out.extend_from_slice(&word.to_be_bytes());
        }
        out
    }

    fn pack_cells(values: &[u64], bits: u8) -> Vec<u64> {
        let per = 64 / usize::from(bits);
        let mut out = vec![0u64; values.len().div_ceil(per)];
        for (i, value) in values.iter().enumerate() {
            out[i / per] |= value << ((i % per) * usize::from(bits));
        }
        out
    }

    fn empty_biomes() -> Vec<u8> {
        container_bytes(0, &[7], &[])
    }

    fn section_bytes(states: &[u8]) -> Vec<u8> {
        let mut out = vec![0x01, 0x00];
        out.extend_from_slice(states);
        out.extend_from_slice(&empty_biomes());
        out
    }

    #[test]
    fn a_section_gains_a_fluid_count_and_keeps_its_block_count() {
        let out = sections(
            ids(),
            &section_bytes(&container_bytes(0, &[FIRST_RUN], &[])),
        )
        .expect("a whole section");
        let mut r = Reader::new(&out);
        assert_eq!(r.take(2), Some(&[0x01, 0x00][..]), "block count survived");
        assert_eq!(r.take(2), Some(&[0x00, 0x00][..]), "fluid count was added");
        assert_eq!(r.u8(), Some(0), "still a single-value palette");
        assert_eq!(r.varint(), Some(moved(FIRST_RUN)));
    }

    #[test]
    fn an_indirect_palette_is_remapped_and_its_indices_are_not() {
        let palette = [BELOW_FIRST_RUN, FIRST_RUN, SECOND_RUN, LAST_RUN];
        let packed = [0x0123_4567_89AB_CDEFu64; 4096 / (64 / 4)];
        let states = container_bytes(4, &palette, &packed);
        let out = sections(ids(), &section_bytes(&states)).expect("a whole section");

        let mut r = Reader::new(&out);
        r.take(4);
        assert_eq!(r.u8(), Some(4));
        assert_eq!(r.count(), Some(palette.len()));
        for id in palette {
            assert_eq!(r.varint(), Some(moved(id)));
        }
        for word in packed {
            assert_eq!(
                r.u64(),
                Some(word),
                "an index into the palette is not an id and must not move"
            );
        }
    }

    #[test]
    fn a_direct_palette_is_unpacked_remapped_and_repacked() {
        const BITS: usize = 15;
        let per_long = 64 / BITS;
        let ids: Vec<i32> = (0..SECTION_STATES)
            .map(|i| match i % 4 {
                0 => BELOW_FIRST_RUN,
                1 => FIRST_RUN,
                2 => SECOND_RUN,
                _ => LAST_RUN,
            })
            .collect();

        let pack = |values: &[i32]| -> Vec<u64> {
            let mut out = vec![0u64; SECTION_STATES.div_ceil(per_long)];
            for (i, id) in values.iter().enumerate() {
                out[i / per_long] |= (*id as u64) << ((i % per_long) * BITS);
            }
            out
        };

        let states = container_bytes(BITS as u8, &[], &pack(&ids));
        let out = sections(self::ids(), &section_bytes(&states)).expect("a whole section");

        const OUT_BITS: usize = 16;
        let expected: Vec<i32> = ids.iter().map(|id| moved(*id)).collect();
        let mut repacked = vec![0u64; SECTION_STATES.div_ceil(64 / OUT_BITS)];
        for (i, id) in expected.iter().enumerate() {
            repacked[i / (64 / OUT_BITS)] |= (*id as u64) << ((i % (64 / OUT_BITS)) * OUT_BITS);
        }
        let mut r = Reader::new(&out);
        r.take(4);
        assert_eq!(
            r.u8(),
            Some(OUT_BITS as u8),
            "widened to this client's global width"
        );
        for word in repacked {
            assert_eq!(r.u64(), Some(word));
        }
        assert_eq!(global_bits(self::ids()), (15, 16));
    }

    #[test]
    fn every_section_in_the_blob_is_rewritten() {
        let one = section_bytes(&container_bytes(0, &[FIRST_RUN], &[]));
        let blob: Vec<u8> = one.iter().chain(&one).chain(&one).copied().collect();
        let out = sections(ids(), &blob).expect("three whole sections");
        assert_eq!(out.len(), blob.len() + 3 * 2, "one fluid count each");
        let mut r = Reader::new(&out);
        for _ in 0..3 {
            r.take(4);
            r.u8();
            assert_eq!(r.varint(), Some(moved(FIRST_RUN)));
            r.u8();
            r.varint();
        }
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn the_chunk_packet_keeps_its_head_and_tail() {
        let blob = section_bytes(&container_bytes(0, &[SECOND_RUN], &[]));
        let tail = [0x00u8, 1, 0, 0, 0, 0, 0, 0, 0, 5, 0, 0, 0, 0, 0];
        let translated_tail = [0x00u8, 1, 5, 0, 0, 0, 0, 0];

        let mut body = Vec::new();
        body.extend_from_slice(&1i32.to_be_bytes());
        body.extend_from_slice(&(-2i32).to_be_bytes());
        write_varint(&mut body, 1);
        write_varint(&mut body, 4);
        write_varint(&mut body, 2);
        body.extend_from_slice(&7u64.to_be_bytes());
        body.extend_from_slice(&9u64.to_be_bytes());
        let head_len = body.len();
        write_varint(&mut body, blob.len() as i32);
        body.extend_from_slice(&blob);
        body.extend_from_slice(&tail);

        let out = level_chunk(ids(), &body).expect("a whole chunk");
        assert_eq!(&out[..head_len], &body[..head_len], "head is untouched");
        let mut r = Reader::new(&out[head_len..]);
        assert_eq!(
            r.count(),
            Some(blob.len() + 2),
            "the length prefix grew by the one fluid count"
        );
        r.take(blob.len() + 2);
        assert_eq!(
            r.rest(),
            translated_tail,
            "no block entities, and the masks reshaped"
        );
    }

    #[test]
    fn a_truncated_chunk_does_not_rewrite() {
        assert!(level_chunk(ids(), &[]).is_none());
        assert!(matches!(
            sections(ids(), &[0x01]),
            Err(Failure {
                bail: Bail::Short,
                ..
            })
        ));
        let short = sections(ids(), &section_bytes(&container_bytes(4, &[1], &[0; 2])));
        assert!(matches!(
            short,
            Err(Failure {
                bail: Bail::Short,
                section: 0,
                part: "block states",
                ..
            })
        ));
    }

    #[test]
    fn an_unmappable_state_says_which_id_stopped_it() {
        let past_the_end = (0..)
            .find(|id| state(ids(), *id).is_none())
            .expect("the table ends somewhere");

        let single = sections(
            ids(),
            &section_bytes(&container_bytes(0, &[past_the_end], &[])),
        );
        assert!(matches!(
            single,
            Err(Failure {
                bail: Bail::NoTarget(id),
                part: "block states",
                ..
            }) if id == past_the_end
        ));

        let indirect = sections(
            ids(),
            &section_bytes(&container_bytes(4, &[past_the_end], &[0; 256])),
        );
        assert!(matches!(
            indirect,
            Err(Failure { bail: Bail::NoTarget(id), .. }) if id == past_the_end
        ));

        let mut packed = [0u64; 1024];
        packed[0] = u64::try_from(past_the_end).expect("a positive id");
        let direct = sections(ids(), &section_bytes(&container_bytes(15, &[], &packed)));
        assert!(matches!(
            direct,
            Err(Failure { bail: Bail::NoTarget(id), .. }) if id == past_the_end
        ));
    }

    #[test]
    fn a_rewritten_column_decodes_in_azalea() {
        let palette = [BELOW_FIRST_RUN, FIRST_RUN, SECOND_RUN, LAST_RUN];
        let one = section_bytes(&container_bytes(4, &palette, &[0x3210_3210_3210_3210; 256]));
        let mut blob = Vec::new();
        for _ in 0..24 {
            blob.extend_from_slice(&one);
        }

        let out = sections(ids(), &blob).expect("a whole column");
        let chunk = azalea_world::Chunk::read_with_dimension_height(
            &mut std::io::Cursor::new(&out[..]),
            384,
            -64,
            &[],
        )
        .expect("azalea decodes the rewritten column");
        assert_eq!(chunk.sections.len(), 24, "one section per sixteen blocks");
        assert_eq!(
            chunk.sections[0].fluid_count, 0,
            "the invented fluid count landed where 775 reads it"
        );
    }

    #[test]
    fn a_narrow_block_container_is_read_at_vanillas_width() {
        let palette = [BELOW_FIRST_RUN, FIRST_RUN, SECOND_RUN, LAST_RUN];
        let one = section_bytes(&container_bytes(2, &palette, &[0x3210_3210_3210_3210; 256]));
        let mut blob = Vec::new();
        for _ in 0..24 {
            blob.extend_from_slice(&one);
        }

        let out = sections(ids(), &blob).expect("a whole column");
        assert_eq!(out[4], 4, "the stored width goes out, not the sent one");
        let chunk = azalea_world::Chunk::read_with_dimension_height(
            &mut std::io::Cursor::new(&out[..]),
            384,
            -64,
            &[],
        )
        .expect("azalea decodes the rewritten column");
        assert_eq!(chunk.sections.len(), 24);
        assert_eq!(chunk.sections[23].states.bits_per_entry, 4);
    }

    #[test]
    fn a_biome_container_expands_from_64_to_4096_cells() {
        let old: Vec<u64> = (0..64).map(|i| (i % 2) as u64).collect();
        let biomes = container_bytes(2, &[7, 9], &pack_cells(&old, 2));
        let mut section = vec![0x01, 0x00, 0x00, 0x02];
        section.extend_from_slice(&container_bytes(0, &[FIRST_RUN], &[]));
        section.extend_from_slice(&biomes);

        let out = sections(ids775(), &section).expect("a whole section");
        let mut r = Reader::new(&out);
        r.take(4);
        assert_eq!(r.u8(), Some(0));
        assert_eq!(
            r.varint(),
            Some(
                ids775()
                    .to_native
                    .map(IdSpace::BlockState, FIRST_RUN)
                    .unwrap()
            )
        );
        assert_eq!(r.u8(), Some(2), "the palette width is kept");
        assert_eq!(r.count(), Some(2));
        assert_eq!((r.varint(), r.varint()), (Some(7), Some(9)));
        let packed: Vec<u64> = (0..128).map(|_| r.u64().unwrap()).collect();
        assert_eq!(r.remaining(), 0);
        let cell = |index: usize| (packed[index / 32] >> ((index % 32) * 2)) & 0b11;
        assert_eq!(cell((9 * 16 + 13) * 16 + 5), 1);
        assert_eq!(cell((9 * 16 + 13) * 16 + 3), 0);
    }

    #[test]
    fn chunks_biomes_expand_their_biome_containers() {
        let old: Vec<u64> = (0..64).map(|i| (i % 2) as u64).collect();
        let mut blob = container_bytes(2, &[7, 9], &pack_cells(&old, 2));
        blob.extend_from_slice(&container_bytes(0, &[7], &[]));

        let mut body = Vec::new();
        write_varint(&mut body, 1);
        body.extend_from_slice(&[3, 0, 0, 0, 0, 0, 0, 5]);
        write_varint(&mut body, blob.len() as i32);
        body.extend_from_slice(&blob);

        let out = chunks_biomes_778(ids777(), &body).expect("a whole packet");
        let mut r = Reader::new(&out);
        assert_eq!(r.count(), Some(1));
        assert_eq!(r.take(8), Some(&[3, 0, 0, 0, 0, 0, 0, 5][..]));
        let len = r.count().unwrap();
        let expanded = r.take(len).unwrap();
        assert_eq!(r.remaining(), 0);
        let mut er = Reader::new(expanded);
        assert_eq!(er.u8(), Some(2));
        assert_eq!(er.count(), Some(2));
        assert_eq!((er.varint(), er.varint()), (Some(7), Some(9)));
        er.take(128 * 8);
        assert_eq!(er.take(2), Some(&container_bytes(0, &[7], &[])[..]));

        let direct: Vec<u64> = (0..64).map(|i| (i % 3) as u64).collect();
        let blob = container_bytes(4, &[], &pack_cells(&direct, 4));
        let mut body = Vec::new();
        write_varint(&mut body, 1);
        body.extend_from_slice(&[0; 8]);
        write_varint(&mut body, blob.len() as i32);
        body.extend_from_slice(&blob);
        let out = chunks_biomes_778(ids777(), &body).expect("a whole packet");
        let mut r = Reader::new(&out);
        r.count();
        r.take(8);
        let len = r.count().unwrap();
        let mut er = Reader::new(r.take(len).unwrap());
        assert_eq!(er.u8(), Some(2), "three biomes take two bits");
        assert_eq!(er.count(), Some(3));
        assert_eq!(
            (er.varint(), er.varint(), er.varint()),
            (Some(0), Some(1), Some(2))
        );
        let first = er.u64().unwrap();
        assert_eq!((first >> (4 * 2)) & 0b11, 1, "cell (4,0,0) is old cell 1");
        assert_eq!(er.remaining(), 127 * 8);
    }

    #[test]
    fn the_failure_names_its_section() {
        let good = section_bytes(&container_bytes(0, &[FIRST_RUN], &[]));
        let bad = section_bytes(&container_bytes(0, &[i32::MAX], &[]));
        let mut blob = good.clone();
        blob.extend_from_slice(&good);
        blob.extend_from_slice(&bad);
        assert!(matches!(
            sections(ids(), &blob),
            Err(Failure {
                bail: Bail::NoTarget(_),
                section: 2,
                ..
            })
        ));
    }

    #[test]
    fn a_block_update_moves_its_state() {
        let mut body = vec![0u8; 8];
        body[7] = 0x2A;
        write_varint(&mut body, LAST_RUN);
        let out = block_update(ids(), &body).unwrap();
        let mut r = Reader::new(&out);
        assert_eq!(r.take(8), Some(&body[..8]), "the position is untouched");
        assert_eq!(r.varint(), Some(moved(LAST_RUN)));
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn a_section_update_moves_states_and_keeps_positions() {
        let changes = [
            (FIRST_RUN, 0xABCu64),
            (SECOND_RUN, 0x001),
            (LAST_RUN, 0xFFF),
        ];
        let mut body = vec![0u8; 8];
        write_varint(&mut body, changes.len() as i32);
        for (id, pos) in changes {
            write_varlong(&mut body, ((*&id as u64) << 12 | pos) as i64);
        }

        let out = section_blocks_update(ids(), &body).unwrap();
        let mut r = Reader::new(&out);
        assert_eq!(r.take(8), Some(&[0u8; 8][..]));
        assert_eq!(r.count(), Some(changes.len()));
        for (id, pos) in changes {
            let packed = r.varlong().unwrap() as u64;
            assert_eq!(packed & 0xFFF, pos, "the position moved");
            assert_eq!(i32::try_from(packed >> 12).unwrap(), moved(id));
        }
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn an_impossible_state_does_not_rewrite() {
        let mut body = vec![0u8; 8];
        write_varint(&mut body, 29_671);
        assert!(block_update(ids(), &body).is_none());
    }

    const ITEM_AT_THE_SEAM: i32 = 230;
    const COMPONENT_AT_THE_SEAM: i32 = 41;
    const COMPONENT_AT_THE_SEAM_NATIVE: i32 = 46;
    const ITEM_AT_THE_SEAM_NATIVE: i32 = 312;
    const COW_VARIANT_774: i32 = 22;
    const COW_VARIANT_775: i32 = 23;

    fn translated(f: impl FnOnce(&mut Reader, &mut Vec<u8>) -> Option<()>, body: &[u8]) -> Vec<u8> {
        let mut r = Reader::new(body);
        let mut out = Vec::new();
        f(&mut r, &mut out).expect("a whole value");
        assert_eq!(r.remaining(), 0, "the walker did not consume the input");
        out
    }

    #[test]
    fn the_item_stack_serializer_is_where_we_think() {
        let mut probe = Vec::new();
        write_varint(&mut probe, SERIALIZER_ITEM_STACK);
        write_varint(&mut probe, 0);
        let mut cursor = std::io::Cursor::new(&probe[..]);
        assert!(matches!(
            azalea::entity::EntityDataValue::azalea_read(&mut cursor),
            Ok(azalea::entity::EntityDataValue::ItemStack(_))
        ));
    }

    #[test]
    fn an_empty_stack_is_a_count_and_nothing_else() {
        let mut body = Vec::new();
        write_varint(&mut body, 0);
        assert_eq!(translated(|r, out| item_stack(ids(), r, out), &body), body);
    }

    #[test]
    fn a_stack_moves_its_item_and_its_component_names() {
        let mut body = Vec::new();
        write_varint(&mut body, 3);
        write_varint(&mut body, ITEM_AT_THE_SEAM);
        write_varint(&mut body, 0);
        write_varint(&mut body, 2);
        write_varint(&mut body, COMPONENT_AT_THE_SEAM - 1);
        write_varint(&mut body, COMPONENT_AT_THE_SEAM);

        let out = translated(|r, out| item_stack(ids(), r, out), &body);
        let mut r = Reader::new(&out);
        assert_eq!(r.varint(), Some(3), "the count is not an id");
        assert_eq!(r.varint(), Some(ITEM_AT_THE_SEAM_NATIVE));
        assert_eq!(r.count(), Some(0));
        assert_eq!(r.count(), Some(2));
        assert_eq!(
            r.varint(),
            Some(COMPONENT_AT_THE_SEAM - 1),
            "below the seam"
        );
        assert_eq!(r.varint(), Some(COMPONENT_AT_THE_SEAM_NATIVE), "at it");
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn an_advancement_icon_becomes_a_template() {
        let nbt_string = |out: &mut Vec<u8>, s: &[u8]| {
            out.push(8);
            out.extend_from_slice(&(s.len() as u16).to_be_bytes());
            out.extend_from_slice(s);
        };
        let mut head = vec![0u8];
        write_varint(&mut head, 1);
        identifier(&mut Reader::new(b"\x0dminecraft:a/b"), &mut head).unwrap();
        head.push(0);
        head.push(1);
        nbt_string(&mut head, b"title");
        nbt_string(&mut head, b"description");

        let mut body = head.clone();
        write_varint(&mut body, 1);
        write_varint(&mut body, ITEM_AT_THE_SEAM);
        write_varint(&mut body, 0);
        write_varint(&mut body, 0);
        let xy = [0x3F, 0x80, 0, 0, 0x40, 0, 0, 0];
        let mut display_tail = Vec::new();
        write_varint(&mut display_tail, 2);
        display_tail.extend_from_slice(&0i32.to_be_bytes());
        let mut holder_tail = Vec::new();
        write_varint(&mut holder_tail, 1);
        write_varint(&mut holder_tail, 1);
        identifier(&mut Reader::new(b"\x04crit"), &mut holder_tail).unwrap();
        holder_tail.push(0);
        let rest = [0, 0, 1];
        body.extend_from_slice(&display_tail);
        body.extend_from_slice(&xy);
        body.extend_from_slice(&holder_tail);
        body.extend_from_slice(&rest);

        let out = update_advancements(ids(), &body).expect("rewrites");
        let mut want = head;
        write_varint(&mut want, ITEM_AT_THE_SEAM_NATIVE);
        write_varint(&mut want, 1);
        write_varint(&mut want, 0);
        write_varint(&mut want, 0);
        want.extend_from_slice(&display_tail);
        want.extend_from_slice(&holder_tail);
        want.extend_from_slice(&xy);
        want.extend_from_slice(&rest);
        assert_eq!(&out[..], &want[..]);
    }

    #[test]
    fn a_damage_resistant_tag_becomes_a_named_holder_set() {
        let kind = DataComponentKind::DamageResistant;
        let id = kind.to_u32() as i32;
        assert_eq!(
            ids().from_native.map(IdSpace::DataComponentType, id),
            Some(id),
            "below the seam, so only the payload moves"
        );
        let tag = b"minecraft:is_fire";
        let mut payload_774 = Vec::new();
        write_varint(&mut payload_774, tag.len() as i32);
        payload_774.extend_from_slice(tag);

        let mut body = Vec::new();
        write_varint(&mut body, 1);
        write_varint(&mut body, 1);
        write_varint(&mut body, 1);
        write_varint(&mut body, 0);
        write_varint(&mut body, id);
        body.extend_from_slice(&payload_774);

        let out = translated(|r, out| item_stack(ids(), r, out), &body);
        let mut cursor = std::io::Cursor::new(&out[..]);
        let stack = azalea_inventory::ItemStack::azalea_read(&mut cursor).expect("decodes as 775");
        assert_eq!(cursor.position() as usize, out.len());
        assert!(!stack.is_empty());

        let mut payload_775 = Vec::new();
        write_varint(&mut payload_775, 0);
        payload_775.extend_from_slice(&payload_774);
        let back = translated(
            |r, out| {
                nested(ids(), Way::Out, kind, r, out)
                    .filter(|&b| b)
                    .map(|_| ())
            },
            &payload_775,
        );
        assert_eq!(back, payload_774);
    }

    #[test]
    fn an_equippable_moves_both_sounds_and_keeps_what_follows_aligned() {
        use azalea_inventory::components::{EquipmentSlot, Equippable, MaxStackSize};
        use azalea_registry::Holder;
        use azalea_registry::builtin::SoundEvent;

        let sound_native = ids()
            .to_native
            .map(IdSpace::SoundEvent, SOUND_774)
            .expect("774 sound 280 exists in 26.2");
        let shearing = Holder::Direct(azalea_core::sound::CustomSound {
            sound_id: "custom:clank".into(),
            range: Some(8.0),
        });
        let kind = DataComponentKind::Equippable;
        let id = kind.to_u32() as i32;
        assert_eq!(
            ids().to_native.map(IdSpace::DataComponentType, id),
            Some(id),
            "below the seam, so only the payload moves"
        );

        let mut wire = Vec::new();
        write_varint(&mut wire, EquipmentSlot::Feet.id() as i32);
        write_varint(&mut wire, SOUND_774 + 1);
        wire.push(1);
        string(&mut wire, "minecraft:iron");
        wire.push(0);
        wire.push(0);
        wire.extend_from_slice(&[1, 1, 1, 0, 0]);
        write_varint(&mut wire, 0);
        string(&mut wire, "custom:clank");
        wire.push(1);
        wire.extend_from_slice(&8f32.to_be_bytes());

        let mut body = Vec::new();
        write_varint(&mut body, 1);
        write_varint(&mut body, 1);
        write_varint(&mut body, 2);
        write_varint(&mut body, 0);
        write_varint(&mut body, id);
        body.extend_from_slice(&wire);
        write_varint(&mut body, DataComponentKind::MaxStackSize.to_u32() as i32);
        write_varint(&mut body, 7);

        let out = translated(|r, out| item_stack(ids(), r, out), &body);
        let mut cursor = std::io::Cursor::new(&out[..]);
        let stack = azalea_inventory::ItemStack::azalea_read(&mut cursor).expect("decodes as 775");
        assert_eq!(cursor.position() as usize, out.len());
        let azalea_inventory::ItemStack::Present(data) = stack else {
            panic!("a present stack");
        };
        let got = data.component_patch.get::<Equippable>().expect("kept");
        assert_eq!(got.slot, EquipmentSlot::Feet);
        assert_eq!(
            got.equip_sound,
            Some(Holder::Reference(
                SoundEvent::from_u32(sound_native as u32).unwrap()
            )),
            "the reference moved"
        );
        assert_eq!(
            got.shearing_sound,
            Some(shearing),
            "the inline sound did not"
        );
        assert_eq!(
            got.asset_id.as_ref().map(|i| i.to_string()),
            Some("minecraft:iron".to_string())
        );
        assert_eq!(
            data.component_patch.get::<MaxStackSize>().map(|m| m.count),
            Some(7),
            "the component after it is intact"
        );
    }

    fn walked(ids: &Ids, way: Way, kind: DataComponentKind, payload: &[u8]) -> Vec<u8> {
        translated(
            |r, out| nested(ids, way, kind, r, out).filter(|&b| b).map(|_| ()),
            payload,
        )
    }

    fn encoded<T: AzBuf>(value: &T) -> Vec<u8> {
        let mut out = Vec::new();
        value.azalea_write(&mut out).unwrap();
        out
    }

    #[test]
    fn a_tools_direct_blocks_move() {
        use azalea_inventory::components::{Tool, ToolRule};
        use azalea_registry::HolderSet;
        use azalea_registry::builtin::BlockKind;

        let tool = |blocks: Vec<i32>| Tool {
            rules: vec![
                ToolRule {
                    blocks: HolderSet::Direct {
                        contents: blocks
                            .iter()
                            .map(|&b| BlockKind::from_u32(b as u32).unwrap())
                            .collect(),
                    },
                    speed: Some(4.0),
                    correct_for_drops: Some(true),
                },
                ToolRule {
                    blocks: HolderSet::Named {
                        key: "minecraft:mineable/pickaxe".into(),
                        contents: vec![],
                    },
                    speed: None,
                    correct_for_drops: None,
                },
            ],
            damage_per_block: 2,
            ..Tool::new()
        };
        let kind = DataComponentKind::Tool;
        for (ids, wire, native) in [
            (ids775(), vec![1, 998], vec![1, 1126]),
            (ids(), vec![157, 158], vec![200, 202]),
        ] {
            for (w, n) in wire.iter().zip(&native) {
                assert_eq!(
                    ids.to_native.map(IdSpace::Block, *w),
                    Some(*n),
                    "the table says so"
                );
            }
            assert_eq!(
                walked(ids, Way::In, kind, &encoded(&tool(wire.clone()))),
                encoded(&tool(native.clone()))
            );
            assert_eq!(
                walked(ids, Way::Out, kind, &encoded(&tool(native))),
                encoded(&tool(wire))
            );
        }
    }

    #[test]
    fn an_equippables_allowed_entities_move() {
        use azalea_inventory::components::{EquipmentSlot, Equippable};
        use azalea_registry::HolderSet;
        use azalea_registry::builtin::SoundEvent;

        let saddle = |entities: [i32; 2]| Equippable {
            slot: EquipmentSlot::Saddle,
            allowed_entities: Some(HolderSet::Direct {
                contents: entities
                    .iter()
                    .map(|&e| EntityKind::from_u32(e as u32).unwrap())
                    .collect(),
            }),
            ..Equippable::new()
        };
        assert_eq!(ids775().to_native.map(IdSpace::EntityType, 130), Some(136));
        assert_eq!(ids775().to_native.map(IdSpace::EntityType, 5), Some(5));
        let kind = DataComponentKind::Equippable;
        let wire_saddle = |entities: [i32; 2]| {
            let mut body = Vec::new();
            write_varint(&mut body, EquipmentSlot::Saddle.id() as i32);
            let equip = ids775()
                .from_native
                .map(
                    IdSpace::SoundEvent,
                    SoundEvent::ItemArmorEquipGeneric.to_u32() as i32,
                )
                .expect("775 has the generic equip sound");
            write_varint(&mut body, equip + 1);
            body.push(0);
            body.push(0);
            body.push(1);
            write_varint(&mut body, 3);
            for entity in entities {
                write_varint(&mut body, entity);
            }
            body.extend_from_slice(&[1, 1, 1, 0, 0]);
            let shearing = ids775()
                .from_native
                .map(
                    IdSpace::SoundEvent,
                    SoundEvent::ItemShearsSnip.to_u32() as i32,
                )
                .expect("775 has the shears sound");
            write_varint(&mut body, shearing + 1);
            body
        };
        assert_eq!(
            walked(ids775(), Way::In, kind, &wire_saddle([5, 130])),
            encoded(&saddle([5, 136]))
        );
        assert_eq!(
            walked(ids775(), Way::Out, kind, &encoded(&saddle([5, 136]))),
            wire_saddle([5, 130])
        );
    }

    #[test]
    fn a_tooltip_display_gains_split_lines_in_778() {
        let kind = DataComponentKind::TooltipDisplay;
        let native = DataComponentKind::MaxStackSize.to_u32() as i32;
        let wire = ids775()
            .from_native
            .map(IdSpace::DataComponentType, native)
            .expect("775 has max_stack_size");
        let mut body = vec![1];
        write_varint(&mut body, 1);
        write_varint(&mut body, wire);
        let out = walked(ids775(), Way::In, kind, &body);
        let mut want = vec![1, 1];
        write_varint(&mut want, 1);
        write_varint(&mut want, native);
        assert_eq!(out, want);
        assert_eq!(walked(ids775(), Way::Out, kind, &want), body);
    }

    #[test]
    fn a_consumable_sound_becomes_optional_in_778() {
        let kind = DataComponentKind::Consumable;
        let sound_native = ids()
            .to_native
            .map(IdSpace::SoundEvent, SOUND_774)
            .expect("774 sound 280 exists in 778");
        let mut wire = Vec::new();
        wire.extend_from_slice(&1.6f32.to_be_bytes());
        write_varint(&mut wire, 0);
        write_varint(&mut wire, SOUND_774 + 1);
        wire.push(1);
        write_varint(&mut wire, 0);
        let mut want = Vec::new();
        want.extend_from_slice(&1.6f32.to_be_bytes());
        want.push(0);
        want.push(1);
        write_varint(&mut want, sound_native + 1);
        want.push(1);
        want.push(0);
        assert_eq!(walked(ids(), Way::In, kind, &wire), want);
        assert_eq!(walked(ids(), Way::Out, kind, &want), wire);
    }

    #[test]
    fn an_inline_instrument_or_song_moves_its_sound() {
        use azalea_inventory::components::{
            Instrument, InstrumentData, JukeboxPlayable, JukeboxSongData,
        };
        use azalea_registry::Holder;
        use azalea_registry::builtin::SoundEvent;

        let native = ids775().to_native.map(IdSpace::SoundEvent, 300).unwrap();
        assert_ne!(native, 300, "pick a sound that moved");
        let sound = |id: i32| Holder::Reference(SoundEvent::from_u32(id as u32).unwrap());
        let horn = |id| Instrument {
            value: Holder::Direct(InstrumentData {
                sound_event: sound(id),
                use_duration: 7.0,
                range: 256.0,
                durability_damage: 0,
                description: "horn".into(),
            }),
        };
        let disc = |id| JukeboxPlayable {
            value: Holder::Direct(JukeboxSongData {
                sound_event: sound(id),
                description: "song".into(),
                length_in_seconds: 90.0,
                comparator_output: 4,
            }),
        };
        let horn_kind = DataComponentKind::Instrument;
        let disc_kind = DataComponentKind::JukeboxPlayable;
        assert_eq!(
            walked(ids775(), Way::In, horn_kind, &horn_wire(300, &horn(300))),
            encoded(&horn(native))
        );
        assert_eq!(
            walked(ids775(), Way::Out, horn_kind, &encoded(&horn(native))),
            horn_wire(300, &horn(300))
        );
        assert_eq!(
            walked(ids775(), Way::In, disc_kind, &encoded(&disc(300))),
            encoded(&disc(native))
        );

        let by_reference = Instrument {
            value: Holder::Reference(
                <azalea_registry::data::Instrument as azalea_registry::DataRegistry>::new_raw(3),
            ),
        };
        assert_eq!(
            walked(ids775(), Way::In, horn_kind, &encoded(&by_reference)),
            encoded(&by_reference)
        );
    }

    fn horn_wire(sound: i32, horn: &azalea_inventory::components::Instrument) -> Vec<u8> {
        let mut bytes = encoded(horn);
        let at = 1 + varint_len(sound + 1) + 8;
        assert_eq!(bytes.remove(at), 0);
        bytes
    }

    #[test]
    fn a_774_lazy_reference_loses_and_regains_its_prefix() {
        use azalea_inventory::components::{Instrument, InstrumentData};
        use azalea_registry::Holder;

        let horn = Instrument {
            value: Holder::Direct(InstrumentData {
                sound_event: Holder::Reference(
                    azalea_registry::builtin::SoundEvent::from_u32(3).unwrap(),
                ),
                use_duration: 7.0,
                range: 256.0,
                durability_damage: 0,
                description: "horn".into(),
            }),
        };
        assert_eq!(
            ids().to_native.map(IdSpace::SoundEvent, 3),
            Some(3),
            "below every sound run"
        );
        let kind = DataComponentKind::Instrument;
        let mut wire = vec![1];
        wire.extend(encoded(&horn));
        let wire = {
            let mut prefixed = vec![1];
            prefixed.extend(horn_wire(3, &horn));
            prefixed
        };
        assert_eq!(walked(ids(), Way::In, kind, &wire), encoded(&horn));
        assert_eq!(walked(ids(), Way::Out, kind, &encoded(&horn)), wire);

        let mut chicken = vec![1];
        write_varint(&mut chicken, 2);
        let out = translated(
            |r, out| payload(ids(), Way::In, DataComponentKind::ChickenVariant, r, out),
            &chicken,
        );
        let mut want = Vec::new();
        write_varint(&mut want, 2);
        assert_eq!(out, want);

        let mut key = vec![0];
        string(&mut key, "minecraft:ponder_goat_horn");
        assert!(
            nested(
                ids(),
                Way::In,
                kind,
                &mut Reader::new(&key),
                &mut Vec::new()
            )
            .is_none()
        );
    }

    fn registry_frame(registry: &str, keys: &[&str]) -> Box<[u8]> {
        let packet = ClientboundRegistryData {
            registry_id: Identifier::new(registry),
            entries: keys
                .iter()
                .map(|key| (Identifier::new(*key), None))
                .collect(),
        };
        let id = PacketTable::native()
            .id(
                Phase::Configuration,
                Direction::Clientbound,
                "registry_data",
            )
            .expect("registry_data");
        let mut frame = Vec::new();
        write_varint(&mut frame, id as i32);
        packet.azalea_write(&mut frame).unwrap();
        frame.into_boxed_slice()
    }

    fn key_form(key: &str) -> Vec<u8> {
        let mut wire = vec![0];
        string(&mut wire, key);
        wire
    }

    #[test]
    fn a_774_lazy_reference_by_key_resolves_through_registry_data() {
        use azalea::connection::PacketTranslator as _;

        let mut translator = Translator::for_protocol(774).expect("a 774 hop");
        let frame = registry_frame(
            "minecraft:instrument",
            &[
                "minecraft:ponder_goat_horn",
                "minecraft:sing_goat_horn",
                "minecraft:seek_goat_horn",
            ],
        );
        assert_eq!(
            translator.inbound(ConnectionProtocol::Configuration, frame.clone()),
            frame
        );
        translator.inbound(
            ConnectionProtocol::Configuration,
            registry_frame(
                "minecraft:chicken_variant",
                &["minecraft:temperate", "minecraft:cold"],
            ),
        );
        let _scope = OrderScope::enter(&translator.order).expect("recorded");

        let mut holder = Vec::new();
        write_varint(&mut holder, 3);
        assert_eq!(
            walked(
                ids(),
                Way::In,
                DataComponentKind::Instrument,
                &key_form("seek_goat_horn")
            ),
            holder
        );

        let mut cold = Vec::new();
        write_varint(&mut cold, 1);
        let out = translated(
            |r, out| payload(ids(), Way::In, DataComponentKind::ChickenVariant, r, out),
            &key_form("minecraft:cold"),
        );
        assert_eq!(out, cold);

        for (kind, key) in [
            (DataComponentKind::Instrument, "minecraft:cold"),
            (DataComponentKind::Instrument, "minecraft:nope"),
            (
                DataComponentKind::JukeboxPlayable,
                "minecraft:seek_goat_horn",
            ),
        ] {
            let wire = key_form(key);
            assert!(
                nested(
                    ids(),
                    Way::In,
                    kind,
                    &mut Reader::new(&wire),
                    &mut Vec::new()
                )
                .is_none()
            );
        }
    }

    #[test]
    fn a_775_translator_records_nothing() {
        use azalea::connection::PacketTranslator as _;

        let mut translator = Translator::for_protocol(775).expect("a 775 hop");
        translator.inbound(
            ConnectionProtocol::Configuration,
            registry_frame("minecraft:instrument", &["minecraft:ponder_goat_horn"]),
        );
        assert!(translator.order.is_none());
        assert!(OrderScope::enter(&translator.order).is_none());
    }

    #[test]
    fn a_failed_walk_reports_the_unmapped_id_and_the_trail() {
        let mut body = Vec::new();
        write_varint(&mut body, 5);
        write_varint(&mut body, ITEM_AT_THE_SEAM);
        write_varint(&mut body, 2);
        write_varint(&mut body, 0);
        let first_at = body.len();
        write_varint(&mut body, DataComponentKind::MaxStackSize.to_u32() as i32);
        write_varint(&mut body, 64);
        let bad_at = body.len();
        write_varint(&mut body, 9999);

        trail::reset();
        assert!(item_stack(ids(), &mut Reader::new(&body), &mut Vec::new()).is_none());
        let report = trail::report(&body);
        assert!(
            report.contains("wire DataComponentType id 9999 names nothing in 26.4"),
            "{report}"
        );
        assert!(
            report.contains(&format!("at byte {} of {}", body.len(), body.len())),
            "{report}"
        );
        assert!(
            report.contains(&format!("stack@0[item {ITEM_AT_THE_SEAM} x5]")),
            "{report}"
        );
        assert!(
            report.contains(&format!(
                "MaxStackSize({})@{first_at}[2b]",
                DataComponentKind::MaxStackSize.to_u32()
            )),
            "{report}"
        );
        assert!(
            report.contains(&format!("?(9999)@{bad_at}[unmapped]")),
            "{report}"
        );
        assert!(report.contains("bytes 0.."), "{report}");
    }

    #[test]
    fn a_failed_walk_reports_the_decode_error_against_its_kind() {
        let mut body = Vec::new();
        write_varint(&mut body, 1);
        write_varint(&mut body, 1);
        write_varint(&mut body, 1);
        write_varint(&mut body, 0);
        write_varint(&mut body, DataComponentKind::Lore.to_u32() as i32);
        write_varint(&mut body, 1);
        body.push(0x7f);

        trail::reset();
        assert!(item_stack(ids(), &mut Reader::new(&body), &mut Vec::new()).is_none());
        let report = trail::report(&body);
        assert!(report.contains("Lore did not decode: "), "{report}");
        assert!(report.contains("[unfinished]"), "{report}");

        trail::reset();
        assert!(trail::reason().contains("the frame ended before the layout did"));
    }

    #[test]
    fn a_component_past_the_seam_keeps_its_payload() {
        let native = DataComponentKind::MapId.to_u32() as i32;
        let wire = ids()
            .from_native
            .map(IdSpace::DataComponentType, native)
            .expect("26.2's map_id exists in 774");
        assert_ne!(wire, native, "pick a component that actually moved");

        let mut body = Vec::new();
        write_varint(&mut body, 1);
        write_varint(&mut body, 0);
        write_varint(&mut body, 1);
        write_varint(&mut body, 0);
        write_varint(&mut body, wire);
        write_varint(&mut body, 1234);

        let out = translated(|r, out| item_stack(ids(), r, out), &body);
        let mut r = Reader::new(&out);
        r.varint();
        r.varint();
        assert_eq!(r.count(), Some(1));
        assert_eq!(r.count(), Some(0));
        assert_eq!(r.varint(), Some(native), "the component moved");
        assert_eq!(r.varint(), Some(1234), "and its payload came with it");
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn entity_metadata_moves_serializer_ids_and_keeps_values() {
        let mut body = Vec::new();
        write_varint(&mut body, 77);
        body.push(0);
        write_varint(&mut body, 0);
        body.push(0x1F);
        body.push(9);
        write_varint(&mut body, COW_VARIANT_774);
        write_varint(&mut body, 3);
        body.push(0xFF);

        let out = entity_data(ids(), &body).expect("a whole packet");
        let mut r = Reader::new(&out);
        assert_eq!(r.varint(), Some(77));
        assert_eq!(r.u8(), Some(0));
        assert_eq!(r.varint(), Some(0));
        assert_eq!(r.u8(), Some(0x1F), "a byte value survived");
        assert_eq!(r.u8(), Some(9));
        assert_eq!(r.varint(), Some(COW_VARIANT_775), "the serializer moved");
        assert_eq!(r.varint(), Some(3), "and its value did not");
        assert_eq!(r.u8(), Some(0xFF));
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn a_stack_inside_metadata_is_translated_too() {
        let mut body = Vec::new();
        write_varint(&mut body, 5);
        body.push(2);
        write_varint(&mut body, SERIALIZER_ITEM_STACK);
        write_varint(&mut body, 1);
        write_varint(&mut body, ITEM_AT_THE_SEAM);
        write_varint(&mut body, 0);
        write_varint(&mut body, 0);
        body.push(0xFF);

        let out = entity_data(ids(), &body).unwrap();
        let mut r = Reader::new(&out);
        r.varint();
        r.u8();
        assert_eq!(r.varint(), Some(SERIALIZER_ITEM_STACK));
        assert_eq!(r.varint(), Some(1));
        assert_eq!(
            r.varint(),
            Some(ITEM_AT_THE_SEAM_NATIVE),
            "the held item moved"
        );
    }

    #[test]
    fn a_stonecutter_result_becomes_a_template_under_the_moved_type() {
        let mut body = Vec::new();
        write_varint(&mut body, 0);
        write_varint(&mut body, 1);
        write_varint(&mut body, 2);
        write_varint(&mut body, 1);
        write_varint(&mut body, 3);
        write_varint(&mut body, 2);
        write_varint(&mut body, 3);
        write_varint(&mut body, 0);
        write_varint(&mut body, 0);

        let out = update_recipes(ids(), &body).expect("rewrites");
        let mut expected = Vec::new();
        write_varint(&mut expected, 0);
        write_varint(&mut expected, 1);
        write_varint(&mut expected, 2);
        write_varint(&mut expected, 1);
        write_varint(&mut expected, SLOT_DISPLAY_ITEM_STACK);
        write_varint(&mut expected, 3);
        write_varint(&mut expected, 2);
        write_varint(&mut expected, 0);
        write_varint(&mut expected, 0);
        assert_eq!(&*out, &expected[..]);
    }

    #[test]
    fn slot_display_types_land_on_the_same_names() {
        use azalea_registry::builtin::SlotDisplay;
        let names = [
            "empty",
            "any_fuel",
            "item",
            "item_stack",
            "tag",
            "smithing_trim",
            "with_remainder",
            "composite",
        ];
        for (old, name) in names.iter().enumerate() {
            let native = SLOT_DISPLAY_TO_NATIVE[old] as u32;
            let kind = SlotDisplay::from_u32(native).expect("in range");
            assert_eq!(kind.to_str().trim_start_matches("minecraft:"), *name);
        }
    }

    #[test]
    fn a_truncated_stack_or_metadata_does_not_rewrite() {
        assert!(entity_data(ids(), &[]).is_none());
        assert!(entity_data(ids(), &[0x01, 0x00]).is_none());
        let mut body = Vec::new();
        write_varint(&mut body, 1);
        assert!(item_stack(ids(), &mut Reader::new(&body), &mut Vec::new()).is_none());
    }

    #[test]
    fn a_short_interact_does_not_rewrite() {
        assert!(interact(&[], true).is_none());
        let mut body = Vec::new();
        write_varint(&mut body, 7);
        write_varint(&mut body, 0);
        body.push(0x01);
        assert!(interact(&body, false).is_none());
    }

    #[test]
    fn an_unrewritable_attack_is_dropped_rather_than_sent() {
        let h = hop();
        let mut frame = Vec::new();
        write_varint(&mut frame, native_serverbound("attack") as i32);
        assert!(
            h.outbound(ConnectionProtocol::Game, frame.into_boxed_slice())
                .is_empty()
        );
    }

    const PAYLOAD_774: [i32; 18] = [
        1, 2, 8, 14, 15, 16, 21, 29, 36, 38, 42, 46, 47, 48, 49, 103, 109, 113,
    ];
    const PARTICLES_774: i32 = 115;

    #[test]
    fn a_particles_payload_shape_survives_the_remap() {
        for wire in 0..PARTICLES_774 {
            let Some(native) = ids().to_native.map(IdSpace::ParticleType, wire) else {
                assert_eq!(wire, 52, "only the removed particle may not map");
                continue;
            };
            let mut alone = Vec::new();
            write_varint(&mut alone, native);
            let mut cursor = std::io::Cursor::new(&alone[..]);
            let payload_free = azalea::entity::particle::Particle::azalea_read(&mut cursor).is_ok();
            let gained_payload = matches!(native, 83 | 84);
            assert_eq!(
                payload_free,
                !PAYLOAD_774.contains(&wire) && !gained_payload,
                "774 particle {wire} lands on 26.4's {native}, which has the other shape"
            );
        }
    }

    #[test]
    fn without_the_remap_these_ids_would_change_shape() {
        let mismatched: Vec<i32> = (0..PARTICLES_774)
            .filter(|wire| {
                let mut alone = Vec::new();
                write_varint(&mut alone, *wire);
                let mut cursor = std::io::Cursor::new(&alone[..]);
                let payload_free =
                    azalea::entity::particle::Particle::azalea_read(&mut cursor).is_ok();
                payload_free == PAYLOAD_774.contains(wire)
            })
            .collect();
        assert_eq!(
            mismatched,
            [
                7, 9, 10, 14, 16, 22, 23, 28, 29, 36, 37, 38, 42, 46, 48, 53, 57, 58, 59, 60, 83,
                84, 103, 109, 113,
            ]
        );
    }

    #[test]
    fn an_item_particle_is_a_template_on_both_wires() {
        use azalea_registry::builtin::ParticleKind;
        let native = ParticleKind::Item.to_u32() as i32;
        let run = |ids: &Ids, wire: &[i32]| {
            let mut body = Vec::new();
            write_varint(
                &mut body,
                ids.from_native.map(IdSpace::ParticleType, native).unwrap(),
            );
            for value in wire {
                write_varint(&mut body, *value);
            }
            let (mut r, mut out, mut probe) = (Reader::new(&body), Vec::new(), Vec::new());
            particle(ids, &mut r, &mut out, &mut probe).expect("a whole particle");
            assert_eq!(r.remaining(), 0);
            out
        };
        let item_775 = 1000;
        let moved = ids775().to_native.map(IdSpace::Item, item_775).unwrap();
        assert_ne!(moved, item_775, "an id past 26.2's first item insertion");
        let want = |item: i32| {
            let mut out = Vec::new();
            for value in [native, item, 1, 0, 0] {
                write_varint(&mut out, value);
            }
            out
        };
        assert_eq!(run(ids775(), &[item_775, 1, 0, 0]), want(moved));
        assert_eq!(
            run(ids(), &[1, ITEM_AT_THE_SEAM, 0, 0]),
            want(ITEM_AT_THE_SEAM_NATIVE)
        );
    }

    fn tag_display(kind: i32, holder_set: bool) -> Vec<u8> {
        let name = b"minecraft:planks";
        let mut out = Vec::new();
        write_varint(&mut out, kind);
        if holder_set {
            write_varint(&mut out, 0);
        }
        write_varint(&mut out, name.len() as i32);
        out.extend_from_slice(name);
        out
    }

    fn hops_with_tag_kind() -> [(&'static Ids, i32); 3] {
        [
            (ids(), 4),
            (ids775(), SLOT_DISPLAY_TAG),
            (&Hop::v776().ids, SLOT_DISPLAY_TAG),
        ]
    }

    #[test]
    fn a_stonecutter_tag_display_becomes_a_holder_set() {
        for (ids, kind) in hops_with_tag_kind() {
            let body = |display: Vec<u8>| {
                let mut out = Vec::new();
                write_varint(&mut out, 0);
                write_varint(&mut out, 1);
                write_varint(&mut out, 0);
                write_varint(&mut out, 14);
                out.extend_from_slice(b"minecraft:logs");
                out.extend_from_slice(&display);
                out
            };
            let out = update_recipes(ids, &body(tag_display(kind, false)));
            assert_eq!(
                out.as_deref(),
                Some(&body(tag_display(SLOT_DISPLAY_TAG, true))[..])
            );
        }
    }

    #[test]
    fn a_777_tag_display_is_already_a_holder_set() {
        let named = {
            let mut body = vec![7, 3];
            body.extend_from_slice(&tag_display(SLOT_DISPLAY_TAG, true));
            body.extend_from_slice(&[0, 0]);
            body
        };
        assert_eq!(
            place_ghost_recipe(ids777(), &named).as_deref(),
            Some(&named[..])
        );

        let mut direct = vec![7, 3];
        write_varint(&mut direct, SLOT_DISPLAY_TAG);
        write_varint(&mut direct, 2);
        write_varint(&mut direct, 1);
        direct.extend_from_slice(&[0, 0]);
        assert_eq!(
            place_ghost_recipe(ids777(), &direct).as_deref(),
            Some(&direct[..])
        );
    }

    #[test]
    fn a_recipe_book_tag_display_becomes_a_holder_set() {
        for (ids, kind) in hops_with_tag_kind() {
            let body = |display: Vec<u8>| {
                let mut out = Vec::new();
                for value in [1, 7, 0, 1] {
                    write_varint(&mut out, value);
                }
                out.extend_from_slice(&display);
                for value in [0, 0, 0, 3] {
                    write_varint(&mut out, value);
                }
                out.extend_from_slice(&[0, 1, 0]);
                out
            };
            let out = recipe_book_add(ids, &body(tag_display(kind, false)));
            assert_eq!(
                out.as_deref(),
                Some(&body(tag_display(SLOT_DISPLAY_TAG, true))[..])
            );
        }
    }

    #[test]
    fn a_ghost_recipe_tag_display_becomes_a_holder_set() {
        for (ids, kind) in hops_with_tag_kind() {
            let body = |display: Vec<u8>| {
                let mut out = Vec::new();
                write_varint(&mut out, 3);
                write_varint(&mut out, 3);
                out.extend_from_slice(&display);
                write_varint(&mut out, 0);
                write_varint(&mut out, 0);
                out
            };
            let out = place_ghost_recipe(ids, &body(tag_display(kind, false)));
            assert_eq!(
                out.as_deref(),
                Some(&body(tag_display(SLOT_DISPLAY_TAG, true))[..])
            );
        }
    }

    #[test]
    fn a_ghost_recipe_moves_its_slot_displays() {
        let item_775 = 1000;
        let moved = ids775().to_native.map(IdSpace::Item, item_775).unwrap();
        let body = |item: i32| {
            let mut out = Vec::new();
            for value in [3, 3] {
                write_varint(&mut out, value);
            }
            for _ in 0..3 {
                write_varint(&mut out, SLOT_DISPLAY_ITEM);
                write_varint(&mut out, item);
            }
            out
        };
        assert_eq!(
            place_ghost_recipe(ids775(), &body(item_775)).as_deref(),
            Some(&body(moved)[..])
        );
        assert!(
            place_ghost_recipe(ids775(), &[3, 9]).is_none(),
            "no such display"
        );
    }

    #[test]
    fn a_block_particle_moves_its_id_and_its_state() {
        let mut body = Vec::new();
        write_varint(&mut body, 109);
        write_varint(&mut body, SECOND_RUN);

        let mut r = Reader::new(&body);
        let mut out = Vec::new();
        particle(ids(), &mut r, &mut out, &mut Vec::new()).expect("a whole particle");
        assert_eq!(r.remaining(), 0);

        let mut r = Reader::new(&out);
        assert_eq!(
            r.varint(),
            Some(DUST_PILLAR_NATIVE),
            "dust_pillar moved by both inserts"
        );
        assert_eq!(r.varint(), Some(moved(SECOND_RUN)));
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn a_measured_particle_keeps_its_payload() {
        let mut body = Vec::new();
        write_varint(&mut body, 103);
        write_varint(&mut body, 40);

        let mut r = Reader::new(&body);
        let mut out = Vec::new();
        particle(ids(), &mut r, &mut out, &mut Vec::new()).unwrap();
        assert_eq!(r.remaining(), 0, "the delay was consumed");

        let mut r = Reader::new(&out);
        assert_eq!(r.varint(), Some(115), "26.3's shriek");
        assert_eq!(r.varint(), Some(40));
    }

    #[test]
    fn a_payload_free_particle_is_its_id_alone() {
        let mut body = Vec::new();
        write_varint(&mut body, 3);
        body.extend_from_slice(&[0xAA, 0xBB]);

        let mut r = Reader::new(&body);
        let mut out = Vec::new();
        particle(ids(), &mut r, &mut out, &mut Vec::new()).unwrap();
        assert_eq!(out, [3], "only the id");
        assert_eq!(r.rest(), [0xAA, 0xBB], "and nothing after it was taken");
    }

    #[test]
    fn current_down_and_bubble_column_up_gain_their_778_f32_on_old_wires() {
        use azalea_registry::builtin::ParticleKind as Kind;
        for ids in [ids(), ids775(), ids776(), ids777()] {
            for (kind, native, default) in [
                (Kind::CurrentDown, 83, 0.5f32),
                (Kind::BubbleColumnUp, 84, 0.0f32),
            ] {
                assert_eq!(kind.to_u32() as i32, native, "{kind:?} is native {native}");
                let wire = ids
                    .from_native
                    .map(IdSpace::ParticleType, native)
                    .expect("the wire has it");
                let mut body = Vec::new();
                write_varint(&mut body, wire);
                body.extend_from_slice(&[0xAA, 0xBB]);

                let mut r = Reader::new(&body);
                let mut out = Vec::new();
                particle(ids, &mut r, &mut out, &mut Vec::new()).expect("a whole particle");
                assert_eq!(
                    r.rest(),
                    [0xAA, 0xBB],
                    "wire {wire}: no wire payload was consumed"
                );
                let mut want = Vec::new();
                write_varint(&mut want, native);
                want.extend_from_slice(&default.to_be_bytes());
                assert_eq!(out, want, "wire {}: {kind:?} gained its default", ids.wire);
            }
        }
    }

    #[test]
    fn level_particles_keeps_its_header() {
        let mut body = vec![1, 0];
        body.extend_from_slice(&[0u8; 3 * 8]);
        body.extend_from_slice(&[0u8; 3 * 4]);
        body.extend_from_slice(&2.5f32.to_be_bytes());
        body.extend_from_slice(&7i32.to_be_bytes());
        write_varint(&mut body, 109);
        write_varint(&mut body, FIRST_RUN);

        let out = level_particles(ids(), &body).expect("a whole packet");
        let mut r = Reader::new(&out);
        assert_eq!(r.varint(), Some(DUST_PILLAR_NATIVE));
        assert_eq!(r.varint(), Some(moved(FIRST_RUN)));
        assert_eq!(r.take(2 + 3 * 8 + 3 * 4), Some(&body[..2 + 3 * 8 + 3 * 4]));
        for _ in 0..3 {
            assert_eq!(r.take(4), Some(&2.5f32.to_be_bytes()[..]));
        }
        assert_eq!(r.varint(), Some(7));
        assert_eq!(r.varint(), Some(0));
        assert_eq!(r.remaining(), 0);
    }

    const SOUND_774: i32 = 280;
    const DUST_PILLAR_NATIVE: i32 = 121;

    #[test]
    fn a_sound_moves_through_the_holder() {
        let native = ids()
            .to_native
            .map(IdSpace::SoundEvent, SOUND_774)
            .expect("774 sound 280 exists in 26.2");
        assert_ne!(native, SOUND_774, "pick a sound that actually moved");

        let mut body = Vec::new();
        write_varint(&mut body, SOUND_774 + 1);
        body.extend_from_slice(&[0xAA; 4]);

        let out = sound(ids(), &body).expect("a whole packet");
        let mut r = Reader::new(&out);
        assert_eq!(
            r.varint(),
            Some(native + 1),
            "the holder is id + 1, not the id"
        );
        assert_eq!(r.rest(), [0xAA; 4], "the rest of the packet is copied");
    }

    #[test]
    fn an_inline_sound_is_passed_through() {
        let mut body = Vec::new();
        write_varint(&mut body, 0);
        write_varint(&mut body, 3);
        body.extend_from_slice(b"a:b");
        body.push(1);
        body.extend_from_slice(&1f32.to_be_bytes());
        body.push(0x77);

        let out = sound(ids(), &body).expect("a whole packet");
        assert_eq!(&*out, &body[..], "an inline sound is copied verbatim");
    }

    #[test]
    fn an_open_screen_moves_its_menu_type() {
        use azalea_registry::builtin::MenuKind;
        let anvil_native = MenuKind::Anvil.to_u32() as i32;
        assert_eq!(anvil_native, 9, "778's anvil, after the jukebox insert");
        for ids in [ids(), ids775(), ids776(), ids777()] {
            let wire_menu = ids
                .from_native
                .map(IdSpace::Menu, anvil_native)
                .expect("the wire has anvil");
            assert_eq!(
                wire_menu, 8,
                "wire {}: anvil sits at 8, before 778's jukebox insert",
                ids.wire
            );
            let mut body = Vec::new();
            write_varint(&mut body, 7);
            write_varint(&mut body, wire_menu);
            body.extend_from_slice(&[0xAA, 0xBB]);
            let out = open_screen(ids, &body).expect("a whole open_screen");
            let mut r = Reader::new(&out);
            assert_eq!(r.varint(), Some(7), "the container id does not move");
            assert_eq!(r.varint(), Some(anvil_native), "the menu type does");
            assert_eq!(r.rest(), [0xAA, 0xBB], "the title is copied");

            let generic_native = MenuKind::Generic9x3.to_u32() as i32;
            let mut body = Vec::new();
            write_varint(&mut body, 7);
            write_varint(
                &mut body,
                ids.from_native
                    .map(IdSpace::Menu, generic_native)
                    .expect("the wire has it"),
            );
            let out = open_screen(ids, &body).unwrap();
            let mut r = Reader::new(&out);
            r.varint();
            assert_eq!(r.varint(), Some(generic_native));
        }

        let wire_id = PacketTable::for_protocol(777)
            .unwrap()
            .id(Phase::Game, Direction::Clientbound, "open_screen")
            .unwrap();
        let mut body = Vec::new();
        write_varint(&mut body, 3);
        write_varint(&mut body, 8);
        body.extend_from_slice(&[0xAA]);
        let out = Hop::v777().inbound(ConnectionProtocol::Game, framed(wire_id, &body));
        let mut want = Vec::new();
        write_varint(&mut want, 3);
        write_varint(&mut want, anvil_native);
        want.extend_from_slice(&[0xAA]);
        assert_eq!(
            &*out,
            &framed(native_id(Direction::Clientbound, "open_screen"), &want)[..]
        );
    }

    #[test]
    fn the_778_move_and_particle_stages_are_registered_only_for_777() {
        for (h, expect) in [
            (hop(), false),
            (hop775(), false),
            (Hop::v776(), false),
            (Hop::v777(), true),
        ] {
            for name in ["move_entity_pos", "move_entity_pos_rot", "level_particles"] {
                let id = native_id(Direction::Clientbound, name) as usize;
                assert_eq!(
                    h.inbound_rewrite[id].layout_778.is_some(),
                    expect,
                    "{} on a {} hop",
                    name,
                    h.ids.wire
                );
            }
            let id = native_id(Direction::Clientbound, "explode") as usize;
            assert!(h.inbound_rewrite[id].layout_778.is_some());
        }
    }

    #[test]
    fn explode_778_moves_its_particle_its_sound_and_every_weighted_one() {
        let _knockback = EXPLOSION_KNOCKBACK_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _ = take_explosion_knockback();
        let sound_native = ids()
            .to_native
            .map(IdSpace::SoundEvent, SOUND_774)
            .expect("774 sound 280 exists in 778");
        let wire_particle = ids777()
            .from_native
            .map(IdSpace::ParticleType, DUST_PILLAR_NATIVE)
            .expect("777 has dust_pillar");
        let wire_state = ids777()
            .from_native
            .map(IdSpace::BlockState, moved(FIRST_RUN))
            .expect("777 has the state");
        let wire_sound = ids777()
            .from_native
            .map(IdSpace::SoundEvent, sound_native)
            .expect("777 has the sound");
        let body_with = |sound_holder: i32, knockback: bool, play_sound: bool| {
            let mut body = Vec::new();
            body.extend_from_slice(&[0u8; 3 * 8]);
            body.extend_from_slice(&2f32.to_be_bytes());
            body.extend_from_slice(&5i32.to_be_bytes());
            body.push(u8::from(knockback));
            if knockback {
                for component in [1.5f64, -2.5, 3.25] {
                    body.extend_from_slice(&component.to_be_bytes());
                }
            }
            write_varint(&mut body, wire_particle);
            write_varint(&mut body, wire_state);
            write_varint(&mut body, sound_holder);
            write_varint(&mut body, 1);
            write_varint(&mut body, 3);
            body.extend_from_slice(&[0u8; 8]);
            write_varint(&mut body, 4);
            body.push(u8::from(play_sound));
            body
        };

        let body = body_with(wire_sound + 1, true, true);
        let out = explode_778(ids777(), &body).expect("a whole packet");
        let mut r = Reader::new(&out);
        assert_eq!(r.take(3 * 8 + 4 + 4), Some(&body[..32]));
        assert_eq!(r.u8(), Some(1), "the particle is present");
        assert_eq!(r.varint(), Some(DUST_PILLAR_NATIVE));
        assert_eq!(r.varint(), Some(moved(FIRST_RUN)));
        assert_eq!(r.u8(), Some(1), "the sound is present");
        assert_eq!(r.varint(), Some(sound_native + 1));
        assert_eq!(r.count(), Some(1));
        assert_eq!(r.varint(), Some(3), "below the seam, so unmoved");
        assert_eq!(r.take(8), Some(&[0u8; 8][..]));
        assert_eq!(r.varint(), Some(4));
        assert_eq!(r.remaining(), 0, "knockback and playSound are gone");
        assert_eq!(
            take_explosion_knockback(),
            Some([1.5, -2.5, 3.25]),
            "the stripped knockback is stashed"
        );
        assert_eq!(
            take_explosion_knockback(),
            None,
            "taking the knockback empties the stash"
        );

        *EXPLOSION_KNOCKBACK
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some([9.0, 9.0, 9.0]);
        let body = body_with(1120, false, true);
        let out = explode_778(ids777(), &body).expect("intentionally_empty");
        let mut r = Reader::new(&out);
        r.take(3 * 8 + 4 + 4);
        assert_eq!(r.u8(), Some(1));
        r.varint();
        r.varint();
        assert_eq!(r.u8(), Some(0), "intentionally_empty becomes absent");
        assert_eq!(r.count(), Some(1), "the weighted list still follows");
        assert_eq!(r.remaining(), 1 + 8 + 1);
        assert_eq!(
            take_explosion_knockback(),
            None,
            "a flagless explosion clears the stash"
        );

        let body = body_with(wire_sound + 1, true, false);
        let out = explode_778(ids777(), &body).expect("a silent explosion");
        let mut r = Reader::new(&out);
        r.take(3 * 8 + 4 + 4);
        assert_eq!(r.u8(), Some(1), "the particle is present");
        assert_eq!(r.varint(), Some(DUST_PILLAR_NATIVE));
        assert_eq!(r.varint(), Some(moved(FIRST_RUN)));
        assert_eq!(r.u8(), Some(0), "playSound false makes the sound absent");
        assert_eq!(r.count(), Some(1), "the weighted list still follows");
        assert_eq!(r.varint(), Some(3));
        assert_eq!(r.take(8), Some(&[0u8; 8][..]));
        assert_eq!(r.varint(), Some(4));
        assert_eq!(r.remaining(), 0);
        assert_eq!(
            take_explosion_knockback(),
            Some([1.5, -2.5, 3.25]),
            "a silent explosion still stashes its knockback"
        );

        let mut body = Vec::new();
        body.extend_from_slice(&[0u8; 3 * 8]);
        body.extend_from_slice(&2f32.to_be_bytes());
        body.extend_from_slice(&5i32.to_be_bytes());
        body.push(0);
        write_varint(&mut body, wire_particle);
        write_varint(&mut body, wire_state);
        write_varint(&mut body, 0);
        write_varint(&mut body, 3);
        body.extend_from_slice(b"a:b");
        body.push(1);
        body.extend_from_slice(&1f32.to_be_bytes());
        write_varint(&mut body, 1);
        write_varint(&mut body, 3);
        body.extend_from_slice(&[0u8; 8]);
        write_varint(&mut body, 4);
        body.push(0);
        let out = explode_778(ids777(), &body).expect("a silent inline explosion");
        let mut r = Reader::new(&out);
        r.take(3 * 8 + 4 + 4);
        assert_eq!(r.u8(), Some(1));
        r.varint();
        r.varint();
        assert_eq!(r.u8(), Some(0), "a silent inline sound becomes absent");
        assert_eq!(r.count(), Some(1), "the weighted list still follows");
        assert_eq!(r.remaining(), 1 + 8 + 1);
    }

    #[test]
    fn explode_778_rewrites_a_775_wire_through_the_hop() {
        let _knockback = EXPLOSION_KNOCKBACK_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let wire_id = PacketTable::v26_1_1()
            .id(Phase::Game, Direction::Clientbound, "explode")
            .unwrap();
        let sound_native = ids()
            .to_native
            .map(IdSpace::SoundEvent, SOUND_774)
            .expect("774 sound 280 exists in 778");
        let wire_particle = ids775()
            .from_native
            .map(IdSpace::ParticleType, DUST_PILLAR_NATIVE)
            .expect("775 has dust_pillar");
        let wire_state = ids775()
            .from_native
            .map(IdSpace::BlockState, moved(FIRST_RUN))
            .expect("775 has the state");
        let wire_sound = ids775()
            .from_native
            .map(IdSpace::SoundEvent, sound_native)
            .expect("775 has the sound");

        let mut body = Vec::new();
        body.extend_from_slice(&[0u8; 3 * 8]);
        body.extend_from_slice(&2f32.to_be_bytes());
        body.extend_from_slice(&5i32.to_be_bytes());
        body.push(0);
        write_varint(&mut body, wire_particle);
        write_varint(&mut body, wire_state);
        write_varint(&mut body, wire_sound + 1);
        write_varint(&mut body, 1);
        write_varint(&mut body, 3);
        body.extend_from_slice(&[0u8; 8]);
        write_varint(&mut body, 4);

        let out = hop775().inbound(ConnectionProtocol::Game, framed(wire_id, &body));
        let mut want = Vec::new();
        want.extend_from_slice(&[0u8; 3 * 8]);
        want.extend_from_slice(&2f32.to_be_bytes());
        want.extend_from_slice(&5i32.to_be_bytes());
        want.push(1);
        write_varint(&mut want, DUST_PILLAR_NATIVE);
        write_varint(&mut want, moved(FIRST_RUN));
        want.push(1);
        write_varint(&mut want, sound_native + 1);
        write_varint(&mut want, 1);
        write_varint(&mut want, 3);
        want.extend_from_slice(&[0u8; 8]);
        write_varint(&mut want, 4);
        assert_eq!(
            &*out,
            &framed(native_id(Direction::Clientbound, "explode"), &want)[..]
        );
    }

    #[test]
    fn the_serializers_with_ids_are_where_we_think() {
        use azalea::entity::EntityDataValue as V;
        let read = |serializer: i32, payload: &[u8]| {
            let mut probe = Vec::new();
            write_varint(&mut probe, serializer);
            probe.extend_from_slice(payload);
            let mut cursor = std::io::Cursor::new(&probe[..]);
            V::azalea_read(&mut cursor)
        };
        let mut state = Vec::new();
        write_varint(&mut state, 1);
        assert!(matches!(
            read(SERIALIZER_BLOCK_STATE, &state),
            Ok(V::BlockState(_))
        ));
        assert!(matches!(
            read(SERIALIZER_OPTIONAL_BLOCK_STATE, &state),
            Ok(V::OptionalBlockState(_))
        ));
        assert!(matches!(
            read(SERIALIZER_PARTICLE, &[3]),
            Ok(V::Particle(_))
        ));
        assert!(matches!(
            read(SERIALIZER_PARTICLES, &[0]),
            Ok(V::Particles(_))
        ));
    }

    #[test]
    fn metadata_moves_block_states_and_particles() {
        let mut body = Vec::new();
        write_varint(&mut body, 4);
        body.push(0);
        write_varint(&mut body, SERIALIZER_BLOCK_STATE);
        write_varint(&mut body, LAST_RUN);
        body.push(1);
        write_varint(&mut body, SERIALIZER_PARTICLES);
        write_varint(&mut body, 1);
        write_varint(&mut body, 109);
        write_varint(&mut body, FIRST_RUN);
        body.push(0xFF);

        let out = entity_data(ids(), &body).expect("a whole packet");
        let mut r = Reader::new(&out);
        r.varint();
        r.u8();
        assert_eq!(r.varint(), Some(SERIALIZER_BLOCK_STATE));
        assert_eq!(r.varint(), Some(moved(LAST_RUN)));
        r.u8();
        assert_eq!(r.varint(), Some(SERIALIZER_PARTICLES));
        assert_eq!(r.count(), Some(1));
        assert_eq!(r.varint(), Some(DUST_PILLAR_NATIVE));
        assert_eq!(r.varint(), Some(moved(FIRST_RUN)));
        assert_eq!(r.u8(), Some(0xFF));
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn a_block_event_moves_the_block_and_not_the_position() {
        let mut body = vec![0u8; 8];
        body[7] = 0x11;
        body.push(1);
        body.push(2);
        write_varint(&mut body, 500);

        let out = block_event(ids(), &body).unwrap();
        let mut r = Reader::new(&out);
        assert_eq!(r.take(10), Some(&body[..10]));
        assert_eq!(r.varint(), Some(559), "past every inserted block");
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn award_stats_moves_blocks_and_items_by_their_own_tables() {
        let mut body = Vec::new();
        write_varint(&mut body, 3);
        write_varint(&mut body, STAT_MINED);
        write_varint(&mut body, 500);
        write_varint(&mut body, 7);
        write_varint(&mut body, STAT_DROPPED);
        write_varint(&mut body, ITEM_AT_THE_SEAM);
        write_varint(&mut body, 8);
        write_varint(&mut body, STAT_KILLED);
        write_varint(&mut body, 40);
        write_varint(&mut body, 9);

        let out = award_stats(ids(), &body).unwrap();
        let mut r = Reader::new(&out);
        assert_eq!(r.count(), Some(3));
        assert_eq!(
            (r.varint(), r.varint(), r.varint()),
            (Some(0), Some(559), Some(7))
        );
        assert_eq!(
            (r.varint(), r.varint(), r.varint()),
            (Some(5), Some(ITEM_AT_THE_SEAM_NATIVE), Some(8))
        );
        assert_eq!(
            (r.varint(), r.varint(), r.varint()),
            (Some(6), Some(41), Some(9)),
            "below `sulfur_cube`, but 26.3 inserted one lower still"
        );
    }

    fn add_entity_bytes(kind: i32, data: i32) -> Vec<u8> {
        let mut body = Vec::new();
        write_varint(&mut body, 11);
        body.extend_from_slice(&[0u8; 16]);
        write_varint(&mut body, kind);
        body.extend_from_slice(&[0u8; 3 * 8]);
        body.push(0);
        body.extend_from_slice(&[0u8; 3]);
        write_varint(&mut body, data);
        body
    }

    #[test]
    fn a_falling_block_moves_its_state_and_nothing_else_does() {
        let falling = EntityKind::FallingBlock.to_u32() as i32;
        let falling_wire = ids().from_native.map(IdSpace::EntityType, falling).unwrap();
        let out =
            add_entity(ids(), &add_entity_bytes(falling_wire, LAST_RUN)).expect("a falling block");
        let mut r = Reader::new(&out);
        r.varint();
        r.take(16);
        assert_eq!(r.varint(), Some(falling));
        r.take(3 * 8 + 1 + 3);
        assert_eq!(r.varint(), Some(moved(LAST_RUN)));

        let arrow = EntityKind::Arrow.to_u32() as i32;
        let body = add_entity_bytes(arrow, LAST_RUN);
        assert_eq!(
            add_entity(ids(), &body).as_deref(),
            Some(&body[..]),
            "only a falling block reads that field as a state"
        );
    }

    #[test]
    fn the_two_block_breaking_level_events_move_their_data() {
        for kind in [LEVEL_EVENT_DESTROY_BLOCK, LEVEL_EVENT_BRUSH_COMPLETE] {
            let mut body = Vec::new();
            body.extend_from_slice(&kind.to_be_bytes());
            body.extend_from_slice(&[0u8; 8]);
            body.extend_from_slice(&FIRST_RUN.to_be_bytes());
            body.push(1);

            let out = level_event(ids(), &body).unwrap_or_else(|| panic!("event {kind}"));
            let mut r = Reader::new(&out);
            assert_eq!(r.take(4 + 8), Some(&body[..12]));
            assert_eq!(
                i32::from_be_bytes(r.take(4).unwrap().try_into().unwrap()),
                moved(FIRST_RUN)
            );
            assert_eq!(r.u8(), Some(1));
        }
        let mut body = Vec::new();
        body.extend_from_slice(&2013u32.to_be_bytes());
        body.extend_from_slice(&[0u8; 8]);
        body.extend_from_slice(&30i32.to_be_bytes());
        body.push(0);
        assert_eq!(level_event(ids(), &body).as_deref(), Some(&body[..]));
    }

    #[test]
    fn a_hashed_stack_moves_its_ids_backwards() {
        let mut body = vec![1];
        write_varint(&mut body, ITEM_AT_THE_SEAM_NATIVE);
        write_varint(&mut body, 2);
        write_varint(&mut body, 1);
        write_varint(&mut body, COMPONENT_AT_THE_SEAM_NATIVE);
        body.extend_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
        write_varint(&mut body, 1);
        write_varint(&mut body, COMPONENT_AT_THE_SEAM_NATIVE + 2);

        let mut r = Reader::new(&body);
        let mut out = Vec::new();
        assert_eq!(hashed_stack(ids(), &mut r, &mut out), Some(true));
        assert_eq!(r.remaining(), 0);

        let mut r = Reader::new(&out);
        assert_eq!(r.u8(), Some(1));
        assert_eq!(r.varint(), Some(ITEM_AT_THE_SEAM));
        assert_eq!(r.varint(), Some(2), "the count is not an id");
        assert_eq!(r.count(), Some(1));
        assert_eq!(r.varint(), Some(COMPONENT_AT_THE_SEAM));
        assert_eq!(r.take(4), Some(&[0xDE, 0xAD, 0xBE, 0xEF][..]));
        assert_eq!(r.count(), Some(1));
        assert_eq!(r.varint(), Some(COMPONENT_AT_THE_SEAM + 1));
    }

    #[test]
    fn a_hashed_stack_from_azaleas_writer_walks_whole() {
        use azalea::protocol::packets::game::s_container_click::{HashedPatchMap, HashedStack};
        let stack = HashedStack(Some(
            azalea::protocol::packets::game::s_container_click::HashedActualItem {
                kind: azalea_registry::builtin::ItemKind::Stone,
                count: 1,
                components: HashedPatchMap {
                    added_components: vec![
                        (DataComponentKind::CustomName, Default::default()),
                        (DataComponentKind::Lore, Default::default()),
                    ],
                    removed_components: vec![DataComponentKind::Food],
                },
                modded_kind: None,
            },
        ));
        let mut body = Vec::new();
        stack.azalea_write(&mut body).unwrap();
        let mut r = Reader::new(&body);
        assert_eq!(hashed_stack(ids(), &mut r, &mut Vec::new()), Some(true));
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn a_775_only_item_empties_the_desync_check_rather_than_the_frame() {
        const GOLDEN_DANDELION: i32 = 299;
        assert_eq!(
            ids().from_native.map(IdSpace::Item, GOLDEN_DANDELION),
            None,
            "775 inserted this one, so 774 has nothing to call it"
        );

        let mut body = Vec::new();
        write_varint(&mut body, 1);
        write_varint(&mut body, 2);
        body.extend_from_slice(&3i16.to_be_bytes());
        body.push(0);
        write_varint(&mut body, 0);
        write_varint(&mut body, 1);
        body.extend_from_slice(&4u16.to_be_bytes());
        body.push(1);
        write_varint(&mut body, GOLDEN_DANDELION);
        write_varint(&mut body, 1);
        write_varint(&mut body, 0);
        write_varint(&mut body, 0);
        body.push(0);

        let out = container_click(ids(), &body).expect("the click still goes out");
        let mut r = Reader::new(&out);
        assert_eq!((r.varint(), r.varint()), (Some(1), Some(2)));
        r.take(3);
        r.varint();
        assert_eq!(r.count(), Some(0), "the map was emptied, not the frame");
        assert_eq!(r.u8(), Some(0), "the cursor was empty already");
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn a_creative_slot_moves_its_item_and_copies_delimited_payloads() {
        let mut body = 9u16.to_be_bytes().to_vec();
        write_varint(&mut body, 1);
        write_varint(&mut body, ITEM_AT_THE_SEAM_NATIVE);
        write_varint(&mut body, 1);
        write_varint(&mut body, 0);
        write_varint(&mut body, COMPONENT_AT_THE_SEAM_NATIVE);
        write_varint(&mut body, 3);
        body.extend_from_slice(&[1, 2, 3]);

        let out = creative_slot(ids(), &body).expect("a whole stack");
        let mut r = Reader::new(&out);
        assert_eq!(r.take(2), Some(&9u16.to_be_bytes()[..]));
        assert_eq!(r.varint(), Some(1));
        assert_eq!(r.varint(), Some(ITEM_AT_THE_SEAM));
        assert_eq!((r.count(), r.count()), (Some(1), Some(0)));
        assert_eq!(r.varint(), Some(COMPONENT_AT_THE_SEAM));
        assert_eq!(r.count(), Some(3), "the payload keeps its own length");
        assert_eq!(r.take(3), Some(&[1, 2, 3][..]));
        assert_eq!(r.remaining(), 0);
    }

    const MODDED_774: i32 = 1505 + 7;
    const MODDED_NATIVE: i32 = 1686 + 7;

    #[test]
    fn a_modded_stack_comes_in_past_the_end_and_the_walk_goes_on() {
        let mut body = Vec::new();
        write_varint(&mut body, 1);
        write_varint(&mut body, 2);
        write_varint(&mut body, 2);
        for item in [MODDED_774, ITEM_AT_THE_SEAM] {
            write_varint(&mut body, 1);
            write_varint(&mut body, item);
            write_varint(&mut body, 0);
            write_varint(&mut body, 0);
        }
        write_varint(&mut body, 0);

        let out = container_set_content(ids(), &body).expect("the walk does not stop");
        let mut r = Reader::new(&out);
        assert_eq!(
            (r.varint(), r.varint(), r.count()),
            (Some(1), Some(2), Some(2))
        );
        for item in [MODDED_NATIVE, ITEM_AT_THE_SEAM_NATIVE] {
            assert_eq!(r.varint(), Some(1));
            assert_eq!(r.varint(), Some(item));
            assert_eq!((r.count(), r.count()), (Some(0), Some(0)));
        }
        assert_eq!(r.varint(), Some(0));
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn a_creative_slot_sends_a_modded_item_back_as_itself() {
        let mut body = 9u16.to_be_bytes().to_vec();
        write_varint(&mut body, 1);
        write_varint(&mut body, MODDED_NATIVE);
        write_varint(&mut body, 0);
        write_varint(&mut body, 0);

        let out = creative_slot(ids(), &body).expect("a whole stack");
        let mut r = Reader::new(&out);
        assert_eq!(r.take(2), Some(&9u16.to_be_bytes()[..]));
        assert_eq!(r.varint(), Some(1), "not cleared");
        assert_eq!(r.varint(), Some(MODDED_774));
        assert_eq!((r.count(), r.count()), (Some(0), Some(0)));
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn a_hashed_modded_stack_maps_back() {
        let mut body = vec![1];
        write_varint(&mut body, MODDED_NATIVE);
        write_varint(&mut body, 1);
        write_varint(&mut body, 0);
        write_varint(&mut body, 0);

        let mut r = Reader::new(&body);
        let mut out = Vec::new();
        assert_eq!(hashed_stack(ids(), &mut r, &mut out), Some(true));
        let mut r = Reader::new(&out);
        assert_eq!(r.u8(), Some(1));
        assert_eq!(r.varint(), Some(MODDED_774));
    }

    fn container_ids() -> (i32, i32) {
        let native = DataComponentKind::Container.to_u32() as i32;
        let wire = ids()
            .from_native
            .map(IdSpace::DataComponentType, native)
            .expect("774 has container");
        (native, wire)
    }

    #[test]
    fn a_shulker_box_becomes_optional_templates_and_keeps_what_follows_aligned() {
        let (native, wire) = container_ids();
        let mut body = Vec::new();
        for v in [
            1,
            5,
            1,
            0,
            wire,
            2,
            0,
            3,
            ITEM_AT_THE_SEAM,
            0,
            1,
            COMPONENT_AT_THE_SEAM,
        ] {
            write_varint(&mut body, v);
        }
        for v in [1, 7, 0, 0] {
            write_varint(&mut body, v);
        }

        let out = translated(
            |r, out| {
                item_stack(ids(), r, out)?;
                item_stack(ids(), r, out)
            },
            &body,
        );
        let mut expected = Vec::new();
        for v in [
            1,
            5,
            1,
            0,
            native,
            2,
            0,
            1,
            ITEM_AT_THE_SEAM_NATIVE,
            3,
            0,
            1,
            COMPONENT_AT_THE_SEAM_NATIVE,
            1,
            7,
            0,
            0,
        ] {
            write_varint(&mut expected, v);
        }
        assert_eq!(out, expected);
    }

    #[test]
    fn a_creative_shulker_box_goes_out_in_774s_layout() {
        let (native, wire) = container_ids();
        let mut payload = Vec::new();
        for v in [1, 1, ITEM_AT_THE_SEAM_NATIVE, 3, 0, 0] {
            write_varint(&mut payload, v);
        }
        let mut body = 9u16.to_be_bytes().to_vec();
        for v in [1, 5, 1, 0, native, payload.len() as i32] {
            write_varint(&mut body, v);
        }
        body.extend_from_slice(&payload);

        let out = creative_slot(ids(), &body).expect("a whole stack");
        let mut expected = 9u16.to_be_bytes().to_vec();
        let mut wire_payload = Vec::new();
        for v in [1, 3, ITEM_AT_THE_SEAM, 0, 0] {
            write_varint(&mut wire_payload, v);
        }
        for v in [1, 5, 1, 0, wire, wire_payload.len() as i32] {
            write_varint(&mut expected, v);
        }
        expected.extend_from_slice(&wire_payload);
        assert_eq!(out.as_ref(), &expected[..]);
    }

    #[test]
    fn a_creative_damage_type_goes_out_behind_its_prefix() {
        let native = DataComponentKind::DamageType.to_u32() as i32;
        let wire = ids()
            .from_native
            .map(IdSpace::DataComponentType, native)
            .expect("774 has damage_type");
        let mut body = 9u16.to_be_bytes().to_vec();
        for v in [1, 5, 1, 0, native, 1, 7] {
            write_varint(&mut body, v);
        }

        let out = creative_slot(ids(), &body).expect("a whole stack");
        let mut expected = 9u16.to_be_bytes().to_vec();
        for v in [1, 5, 1, 0, wire, 2] {
            write_varint(&mut expected, v);
        }
        expected.extend_from_slice(&[1, 7]);
        assert_eq!(out.as_ref(), &expected[..]);
    }

    #[test]
    fn a_creative_slot_of_a_26_2_only_item_is_cleared() {
        let mut body = 9u16.to_be_bytes().to_vec();
        write_varint(&mut body, 1);
        write_varint(&mut body, 299);
        write_varint(&mut body, 0);
        write_varint(&mut body, 0);

        let out = creative_slot(ids(), &body).expect("the slot is still set");
        let mut r = Reader::new(&out);
        assert_eq!(r.take(2), Some(&9u16.to_be_bytes()[..]));
        assert_eq!(r.varint(), Some(0), "an empty stack is a zero count");
        assert_eq!(r.remaining(), 0);
    }

    fn string(out: &mut Vec<u8>, s: &str) {
        write_varint(out, s.len() as i32);
        out.extend_from_slice(s.as_bytes());
    }

    fn profile_bytes() -> Vec<u8> {
        let mut body = 7u128.to_be_bytes().to_vec();
        string(&mut body, "Steve");
        write_varint(&mut body, 1);
        string(&mut body, "textures");
        string(&mut body, "e30=");
        body.push(1);
        string(&mut body, "c2ln");
        body
    }

    #[test]
    fn login_finished_gains_a_nil_session_id() {
        let body = profile_bytes();
        let out = login_finished(ids775(), &body).expect("a whole profile");
        assert_eq!(&out[..body.len()], &body[..]);
        assert_eq!(&out[body.len()..], &[0u8; 17], "nil session plus options");

        let mut cursor = std::io::Cursor::new(&out[..]);
        let packet =
            azalea_protocol::packets::login::ClientboundLoginFinished::azalea_read(&mut cursor)
                .expect("decodes as 778");
        assert_eq!(cursor.position() as usize, out.len());
        assert!(packet.session_id.is_nil());
        assert_eq!(packet.options.options, 0);
        assert_eq!(packet.game_profile.name, "Steve");

        assert_eq!(login_finished(ids775(), &out).as_deref(), Some(&out[..]));
        assert_eq!(
            login_finished(ids777(), &out[..out.len() - 1]).as_deref(),
            Some(&out[..])
        );
        let mut long = out.to_vec();
        long.push(0);
        assert!(login_finished(ids777(), &long).is_none());
    }

    #[test]
    fn the_login_phase_rewrites_login_finished() {
        let id = PacketTable::native()
            .id(Phase::Login, Direction::Clientbound, "login_finished")
            .expect("26.4 has login_finished");
        let body = profile_bytes();
        for h in [hop(), hop775(), Hop::v777()] {
            let out = h.inbound(ConnectionProtocol::Login, framed(id, &body));
            let mut want = framed(id, &body).into_vec();
            want.extend_from_slice(&[0; 17]);
            assert_eq!(&*out, &want[..]);
        }
    }

    fn login_head() -> Vec<u8> {
        let mut body = 42i32.to_be_bytes().to_vec();
        body.push(0);
        write_varint(&mut body, 1);
        string(&mut body, "minecraft:overworld");
        write_varint(&mut body, 20);
        write_varint(&mut body, 10);
        write_varint(&mut body, 8);
        body.extend_from_slice(&[0, 1, 0]);
        write_varint(&mut body, 0);
        string(&mut body, "minecraft:overworld");
        body.extend_from_slice(&123i64.to_be_bytes());
        body.push(0);
        body.push(0xFF);
        body.extend_from_slice(&[0, 0]);
        body.push(1);
        string(&mut body, "minecraft:the_nether");
        body.extend_from_slice(&5u64.to_be_bytes());
        write_varint(&mut body, 0);
        write_varint(&mut body, 63);
        body
    }

    #[test]
    fn login_gains_online_mode_before_secure_chat() {
        let _seed = WIRE_SEED_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let head = login_head();
        let mut body = head.clone();
        body.push(1);
        let out = login(ids775(), &body).expect("a whole login");
        assert_eq!(&out[..head.len()], &head[..]);
        assert_eq!(&out[head.len()..], &[ONLINE_MODE, 1]);

        let at = out
            .iter()
            .rposition(|&b| b == 0xFF)
            .expect("the previous game type");
        let out = login_777(ids775(), &out).expect("a whole 26.2 login");
        assert_eq!(out[at], 0);
        let out = login_778(ids775(), &out).expect("a whole 26.4 login");
        let mut cursor = std::io::Cursor::new(&out[..]);
        let packet =
            azalea_protocol::packets::game::c_login::ClientboundLogin::azalea_read(&mut cursor)
                .expect("decodes as 26.4");
        assert_eq!(cursor.position() as usize, out.len());
        assert!(!packet.online_mode);
        assert!(
            packet.enforces_secure_chat,
            "the old last byte is still last"
        );
        assert_eq!(packet.common.sea_level, 63);

        assert!(login(ids775(), &head).is_none());
        let mut long = body.clone();
        long.push(0);
        assert!(login(ids775(), &long).is_none());
    }

    struct Team {
        name: Vec<u8>,
        display: Vec<u8>,
        prefix: Vec<u8>,
        suffix: Vec<u8>,
        players: Vec<u8>,
    }

    fn team() -> Team {
        let text = |out: &mut Vec<u8>, extra: &[u8], value: &[u8]| {
            out.push(10);
            out.extend_from_slice(extra);
            out.extend_from_slice(&[8, 0, 4]);
            out.extend_from_slice(b"text");
            out.extend_from_slice(&(value.len() as u16).to_be_bytes());
            out.extend_from_slice(value);
            out.push(0);
        };
        let mut name = Vec::new();
        string(&mut name, "a818536d2b44");
        let mut display = Vec::new();
        text(
            &mut display,
            &[
                8, 0, 5, b'c', b'o', b'l', b'o', b'r', 0, 5, b'w', b'h', b'i', b't', b'e',
            ],
            b"a818536d2b44",
        );
        let mut prefix = Vec::new();
        text(&mut prefix, &[], "\u{a7}a[VIP\u{a7}6+\u{a7}a] ".as_bytes());
        let mut suffix = Vec::new();
        text(&mut suffix, &[], b"");
        let mut players = Vec::new();
        write_varint(&mut players, 3);
        for player in ["HamaKiller", "Zxy1oN", "tamalesfam"] {
            string(&mut players, player);
        }
        Team {
            name,
            display,
            prefix,
            suffix,
            players,
        }
    }

    fn team_775(t: &Team, method: u8, color: i32) -> Vec<u8> {
        let mut body = t.name.clone();
        body.push(method);
        body.extend_from_slice(&t.display);
        body.extend_from_slice(&[3, 0, 1]);
        write_varint(&mut body, color);
        body.extend_from_slice(&t.prefix);
        body.extend_from_slice(&t.suffix);
        body.extend_from_slice(&t.players);
        body
    }

    #[test]
    fn a_team_is_reordered_and_its_colour_becomes_optional() {
        let t = team();
        let out = set_player_team(ids775(), &team_775(&t, 0, 10)).expect("a whole team");
        let mut want = t.name.clone();
        want.push(0);
        want.extend_from_slice(&t.display);
        want.extend_from_slice(&t.prefix);
        want.extend_from_slice(&t.suffix);
        want.extend_from_slice(&[0, 1, 1, 10, 3]);
        want.extend_from_slice(&t.players);
        assert_eq!(&*out, &want[..]);

        let mut cursor = std::io::Cursor::new(&out[..]);
        let packet = azalea_protocol::packets::game::c_set_player_team::ClientboundSetPlayerTeam::azalea_read(
            &mut cursor,
        )
        .expect("decodes as 26.2");
        assert_eq!(cursor.position() as usize, out.len());
        let azalea_protocol::packets::game::c_set_player_team::Method::Add((parameters, players)) =
            packet.method
        else {
            panic!("method 0 is add");
        };
        assert_eq!(format!("{:?}", parameters.color), "Some(Green)");
        assert_eq!(parameters.options, 3);
        assert_eq!(players.len(), 3);
    }

    #[test]
    fn a_team_without_a_colour_and_the_other_methods() {
        let t = team();
        let mut change = team_775(&t, 2, 21);
        change.truncate(change.len() - t.players.len());
        let out = set_player_team(ids775(), &change).expect("a whole change");
        let mut want = t.name.clone();
        want.push(2);
        want.extend_from_slice(&t.display);
        want.extend_from_slice(&t.prefix);
        want.extend_from_slice(&t.suffix);
        want.extend_from_slice(&[0, 1, 0, 3]);
        assert_eq!(&*out, &want[..]);

        let mut join = t.name.clone();
        join.push(3);
        join.extend_from_slice(&t.players);
        assert_eq!(set_player_team(ids775(), &join).as_deref(), Some(&join[..]));
    }

    #[test]
    fn a_spectator_action_goes_out_as_spectate_entity() {
        let id = native_serverbound("spectator_action");
        let wire = PacketTable::v26_1_1()
            .id(Phase::Game, Direction::Serverbound, "spectate_entity")
            .expect("26.1.1 has spectate_entity");

        let out = hop775().outbound(ConnectionProtocol::Game, framed(id, &[43]));
        assert_eq!(&*out, &framed(wire, &[42])[..], "entity 42, sent as itself");

        let mut big = Vec::new();
        write_varint(&mut big, 300 + 1);
        let mut want = Vec::new();
        write_varint(&mut want, 300);
        let out = hop775().outbound(ConnectionProtocol::Game, framed(id, &big));
        assert_eq!(&*out, &framed(wire, &want)[..]);

        assert!(
            hop775()
                .outbound(ConnectionProtocol::Game, framed(id, &[0]))
                .is_empty()
        );
    }

    #[test]
    fn a_774_spectate_is_an_attack_on_the_target() {
        use azalea::connection::PacketTranslator as _;
        let mut t = Translator::for_protocol(774).unwrap();
        let _ = t.outbound(
            ConnectionProtocol::Game,
            framed(native_serverbound("player_input"), &[INPUT_SHIFT]),
        );
        let mut want = Vec::new();
        write_varint(&mut want, 42);
        write_varint(&mut want, ACTION_ATTACK);
        want.push(1);
        assert_eq!(sent_774(&mut t, "spectator_action", &[43]), want);
        assert!(
            t.outbound(
                ConnectionProtocol::Game,
                framed(native_serverbound("spectator_action"), &[0])
            )
            .is_empty()
        );
    }

    #[test]
    fn a_gamerule_request_is_not_sent_to_774() {
        let id = native_serverbound("client_command");
        let wire = PacketTable::v1_21_11()
            .id(Phase::Game, Direction::Serverbound, "client_command")
            .expect("1.21.11 has client_command");
        for action in [0, 1] {
            assert_eq!(
                &*hop().outbound(ConnectionProtocol::Game, framed(id, &[action])),
                &*framed(wire, &[action])
            );
        }
        assert!(
            hop()
                .outbound(ConnectionProtocol::Game, framed(id, &[2]))
                .is_empty()
        );
        assert_eq!(
            &*hop775().outbound(ConnectionProtocol::Game, framed(id, &[2])),
            &*framed(id, &[2])
        );
    }

    #[test]
    fn attributes_move_and_their_modifiers_are_copied() {
        let mut body = Vec::new();
        write_varint(&mut body, 5);
        write_varint(&mut body, 2);
        write_varint(&mut body, 0);
        body.extend_from_slice(&2f64.to_be_bytes());
        write_varint(&mut body, 1);
        string(&mut body, "minecraft:test");
        body.extend_from_slice(&1.5f64.to_be_bytes());
        write_varint(&mut body, 2);
        write_varint(&mut body, 14);
        body.extend_from_slice(&0.08f64.to_be_bytes());
        write_varint(&mut body, 0);

        let mut want = body.clone();
        want[2] = 1;
        let gravity_at = want.len() - 1 - 8 - 1;
        assert_eq!(want[gravity_at], 14);
        want[gravity_at] = 18;

        for ids in [ids(), ids775()] {
            assert_eq!(update_attributes(ids, &body).as_deref(), Some(&want[..]));
        }
        assert!(update_attributes(ids775(), &body[..body.len() - 1]).is_none());
    }

    #[test]
    fn a_block_entity_update_moves_its_type_and_a_beds_goes_nowhere() {
        use azalea_registry::builtin::BlockEntityKind;
        assert!(!BlockEntityKind::is_valid_id(NO_BLOCK_ENTITY_TYPE as u32));
        assert!(BlockEntityKind::is_valid_id(
            NO_BLOCK_ENTITY_TYPE as u32 - 1
        ));

        let update = |kind: i32| {
            let mut body = 0x0123_4567_89AB_CDEFu64.to_be_bytes().to_vec();
            write_varint(&mut body, kind);
            body.extend_from_slice(&[10, 0]);
            body
        };
        let conduit = BlockEntityKind::Conduit.to_u32() as i32;
        for ids in [ids(), ids775()] {
            assert_eq!(
                block_entity_data(ids, &update(26)).as_deref(),
                Some(&update(conduit)[..])
            );
            assert_eq!(
                block_entity_data(ids, &update(25)).as_deref(),
                Some(&update(NO_BLOCK_ENTITY_TYPE)[..])
            );
        }
    }

    #[test]
    fn a_775_section_keeps_its_length_and_moves_its_states() {
        let mut one = vec![0x01, 0x00, 0x00, 0x02];
        one.extend_from_slice(&container_bytes(0, &[24_687], &[]));
        one.extend_from_slice(&empty_biomes());
        let out = sections(ids775(), &one).expect("a whole section");
        assert_eq!(
            out.len(),
            one.len(),
            "no fluid count added; both ids take three bytes"
        );
        let mut r = Reader::new(&out);
        assert_eq!(
            r.take(4),
            Some(&[0x01, 0x00, 0x00, 0x02][..]),
            "both counts as sent"
        );
        assert_eq!(r.u8(), Some(0));
        assert_eq!(r.varint(), Some(31_358));
    }

    #[test]
    fn chunk_block_entities_move_and_beds_are_left_out() {
        let entry = |kind: i32, tag: &[u8]| {
            let mut out = vec![0x12, 0x00, 0x40];
            write_varint(&mut out, kind);
            out.extend_from_slice(tag);
            out
        };
        let empty_compound = [10u8, 0];
        let no_tag = [0u8];
        let mut wire = Vec::new();
        write_varint(&mut wire, 3);
        wire.extend_from_slice(&entry(26, &empty_compound));
        wire.extend_from_slice(&entry(25, &empty_compound));
        wire.extend_from_slice(&entry(27, &no_tag));
        let light = [0xAA, 0xBB];
        wire.extend_from_slice(&light);

        for ids in [ids(), ids775()] {
            let mut r = Reader::new(&wire);
            let mut out = Vec::new();
            chunk_block_entities(ids, &mut r, &mut out).expect("a whole list");
            assert_eq!(r.rest(), light, "the light is not walked");

            let mut want = Vec::new();
            write_varint(&mut want, 2);
            want.extend_from_slice(&entry(25, &empty_compound));
            want.extend_from_slice(&entry(26, &no_tag));
            assert_eq!(out, want);
        }
    }

    #[test]
    fn an_entity_type_past_the_seam_moves() {
        let out = add_entity(ids775(), &add_entity_bytes(130, 77)).expect("a whole packet");
        assert_eq!(
            &*out,
            &add_entity_bytes(136, 77)[..],
            "the data is not a state here"
        );

        let falling = EntityKind::FallingBlock.to_u32() as i32;
        let falling_wire = ids775()
            .from_native
            .map(IdSpace::EntityType, falling)
            .unwrap();
        let out = add_entity(ids775(), &add_entity_bytes(falling_wire, 24_687)).unwrap();
        assert_eq!(&*out, &add_entity_bytes(falling, 31_358)[..]);
    }

    #[test]
    fn a_kill_stat_moves_its_entity_type() {
        let mut body = Vec::new();
        write_varint(&mut body, 1);
        write_varint(&mut body, STAT_KILLED_BY);
        write_varint(&mut body, 130);
        write_varint(&mut body, 2);
        let out = award_stats(ids775(), &body).unwrap();
        let mut r = Reader::new(&out);
        assert_eq!(r.count(), Some(1));
        assert_eq!(
            (r.varint(), r.varint(), r.varint()),
            (Some(STAT_KILLED_BY), Some(136), Some(2))
        );
    }

    #[test]
    fn a_775_container_keeps_its_layout_and_moves_its_ids() {
        let container = DataComponentKind::Container.to_u32() as i32;
        let wire_container = ids775()
            .from_native
            .map(IdSpace::DataComponentType, container)
            .expect("775 has container");
        let stack = |item: i32, kind: i32| {
            let mut body = Vec::new();
            for v in [1, 1, 1, 0, kind, 2, 1, item, 3, 0, 0, 0] {
                write_varint(&mut body, v);
            }
            body
        };
        let wire = stack(26, wire_container);
        let out = translated(|r, out| item_stack(ids775(), r, out), &wire);
        assert_eq!(out, stack(65, container));

        let mut cursor = std::io::Cursor::new(&out[..]);
        azalea_inventory::ItemStack::azalea_read(&mut cursor).expect("decodes as 26.2");
        assert_eq!(cursor.position() as usize, out.len());
    }

    #[test]
    fn a_775_slot_display_keeps_its_type_and_moves_its_ids() {
        let mut wire = Vec::new();
        for v in [SLOT_DISPLAY_ONLY_WITH_COMPONENT, SLOT_DISPLAY_ITEM, 26, 78] {
            write_varint(&mut wire, v);
        }
        let out = translated(|r, out| slot_display(ids775(), r, out), &wire);
        let mut want = Vec::new();
        for v in [SLOT_DISPLAY_ONLY_WITH_COMPONENT, SLOT_DISPLAY_ITEM, 65, 82] {
            write_varint(&mut want, v);
        }
        assert_eq!(out, want);
    }

    #[test]
    fn an_attribute_modifier_component_moves_its_attribute() {
        use azalea_inventory::components::{
            AttributeModifier, AttributeModifierDisplay, AttributeModifiers,
            AttributeModifiersEntry, EquipmentSlotGroup,
        };
        use azalea_registry::builtin::Attribute;

        let wire_value = AttributeModifiers {
            modifiers: vec![AttributeModifiersEntry {
                kind: Attribute::from_u32(0).unwrap(),
                modifier: AttributeModifier {
                    id: "minecraft:test".into(),
                    amount: 2.0,
                    operation: azalea_core::attribute_modifier_operation::AttributeModifierOperation::AddValue,
                },
                slot: EquipmentSlotGroup::Any,
                display: AttributeModifierDisplay::Default,
            }],
        };
        let kind = DataComponentKind::AttributeModifiers.to_u32() as i32;
        let mut body = Vec::new();
        for v in [1, 1, 1, 0, kind] {
            write_varint(&mut body, v);
        }
        wire_value.azalea_write(&mut body).unwrap();

        let out = translated(|r, out| item_stack(ids775(), r, out), &body);
        let mut cursor = std::io::Cursor::new(&out[..]);
        let stack = azalea_inventory::ItemStack::azalea_read(&mut cursor).expect("decodes as 26.2");
        assert_eq!(cursor.position() as usize, out.len());
        let azalea_inventory::ItemStack::Present(data) = stack else {
            panic!("a present stack");
        };
        let got = data
            .component_patch
            .get::<AttributeModifiers>()
            .expect("kept");
        assert_eq!(got.modifiers[0].kind, Attribute::Armor);
        assert_eq!(got.modifiers[0].modifier.amount, 2.0);
    }

    fn cube_body(entity: i32, size_at: u8) -> Vec<u8> {
        let mut body = Vec::new();
        write_varint(&mut body, entity);
        body.extend_from_slice(&[0, 0, 0x01]);
        body.push(size_at);
        write_varint(&mut body, 1);
        write_varint(&mut body, 3);
        body.push(0xFF);
        body
    }

    fn cube_data(entity: i32, size_at: u8) -> Box<[u8]> {
        framed(
            native_id(Direction::Clientbound, "set_entity_data"),
            &cube_body(entity, size_at),
        )
    }

    #[test]
    fn a_slimes_size_moves_past_ageable_mobs_fields() {
        use azalea::connection::PacketTranslator as _;
        let mut t = Translator::for_protocol(775).expect("775 has a hop");
        let wire = PacketTable::v26_1_1();
        let wire_id = |name| wire.id(Phase::Game, Direction::Clientbound, name).unwrap();
        let add_entity = wire_id("add_entity");
        let slime = ids775()
            .from_native
            .map(IdSpace::EntityType, EntityKind::Slime.to_u32() as i32)
            .unwrap();
        let creeper = ids775()
            .from_native
            .map(IdSpace::EntityType, EntityKind::Creeper.to_u32() as i32)
            .unwrap();

        let _ = t.inbound(
            ConnectionProtocol::Game,
            framed(add_entity, &add_entity_bytes(slime, 0)),
        );
        assert_eq!(
            &*t.inbound(
                ConnectionProtocol::Game,
                framed(wire_id("set_entity_data"), &cube_body(11, 16))
            ),
            &*cube_data(11, 18),
            "the size is where 26.2's Slime reads it"
        );
        assert_eq!(
            &*t.inbound(
                ConnectionProtocol::Game,
                framed(wire_id("set_entity_data"), &cube_body(11, 18))
            ),
            &*cube_data(11, 20),
            "anything past 16 moves too"
        );

        let mut creeper_spawn = add_entity_bytes(creeper, 0);
        creeper_spawn[0] = 12;
        let _ = t.inbound(ConnectionProtocol::Game, framed(add_entity, &creeper_spawn));
        assert_eq!(
            &*t.inbound(
                ConnectionProtocol::Game,
                framed(wire_id("set_entity_data"), &cube_body(12, 16))
            ),
            &*cube_data(12, 16)
        );

        let mut removal = Vec::new();
        write_varint(&mut removal, 1);
        write_varint(&mut removal, 11);
        let _ = t.inbound(
            ConnectionProtocol::Game,
            framed(wire_id("remove_entities"), &removal),
        );
        assert_eq!(
            &*t.inbound(
                ConnectionProtocol::Game,
                framed(wire_id("set_entity_data"), &cube_body(11, 16))
            ),
            &*cube_data(11, 16)
        );
    }

    #[test]
    fn a_short_metadata_frame_is_left_alone() {
        let runs = [Run {
            from: 16,
            offset: 2,
        }];
        assert!(shifted_metadata(&[0x0B, 16], &runs).is_none());
        let mut body = vec![0x0B, 16];
        write_varint(&mut body, 1);
        assert!(
            shifted_metadata(&body, &runs).is_none(),
            "an int with no value"
        );
    }

    fn byte_field(index: u8, value: u8) -> Vec<u8> {
        let mut body = Vec::new();
        write_varint(&mut body, 11);
        body.extend_from_slice(&[index, 0, value]);
        body.push(0xFF);
        body
    }

    #[test]
    fn a_774_sheeps_colour_moves_past_age_locked() {
        use azalea::connection::PacketTranslator as _;
        let wire = PacketTable::v1_21_11();
        let wire_id = |name| wire.id(Phase::Game, Direction::Clientbound, name).unwrap();
        let sheep_native = EntityKind::Sheep.to_u32() as i32;
        let sheep_774 = ids()
            .from_native
            .map(IdSpace::EntityType, sheep_native)
            .expect("774 has sheep");
        let mut t = Translator::for_protocol(774).expect("774 has a hop");

        let _ = t.inbound(
            ConnectionProtocol::Game,
            framed(wire_id("add_entity"), &add_entity_bytes(sheep_774, 0)),
        );
        let set_entity_data = native_id(Direction::Clientbound, "set_entity_data");
        assert_eq!(
            &*t.inbound(
                ConnectionProtocol::Game,
                framed(wire_id("set_entity_data"), &byte_field(17, 14))
            ),
            &*framed(set_entity_data, &byte_field(18, 14)),
            "red wool, where 26.2's Sheep reads it"
        );
        assert_eq!(
            &*t.inbound(
                ConnectionProtocol::Game,
                framed(wire_id("set_entity_data"), &byte_field(0, 1))
            ),
            &*framed(set_entity_data, &byte_field(0, 1)),
            "Entity's own flags do not move"
        );

        let zombie_774 = ids()
            .from_native
            .map(IdSpace::EntityType, EntityKind::Zombie.to_u32() as i32)
            .unwrap();
        let _ = t.inbound(
            ConnectionProtocol::Game,
            framed(wire_id("add_entity"), &add_entity_bytes(zombie_774, 0)),
        );
        assert_eq!(
            &*t.inbound(
                ConnectionProtocol::Game,
                framed(wire_id("set_entity_data"), &byte_field(17, 1))
            ),
            &*framed(set_entity_data, &byte_field(17, 1))
        );
    }

    #[test]
    fn a_failed_metadata_frame_is_not_shifted() {
        use azalea::connection::PacketTranslator as _;
        let wire = PacketTable::v1_21_11();
        let wire_id = |name| wire.id(Phase::Game, Direction::Clientbound, name).unwrap();
        let sheep_774 = ids()
            .from_native
            .map(IdSpace::EntityType, EntityKind::Sheep.to_u32() as i32)
            .unwrap();
        assert_eq!(ids().to_native.map(IdSpace::EntityDataSerializer, 39), None);
        let mut t = Translator::for_protocol(774).unwrap();
        let _ = t.inbound(
            ConnectionProtocol::Game,
            framed(wire_id("add_entity"), &add_entity_bytes(sheep_774, 0)),
        );

        let mut body = Vec::new();
        write_varint(&mut body, 11);
        body.push(17);
        write_varint(&mut body, 39);
        body.extend_from_slice(&[0u8; 12]);
        body.push(0xFF);
        assert!(
            shifted_metadata(
                &body,
                &[Run {
                    from: 17,
                    offset: 1
                }]
            )
            .is_some(),
            "it would shift"
        );
        assert_eq!(
            &*t.inbound(
                ConnectionProtocol::Game,
                framed(wire_id("set_entity_data"), &body)
            ),
            &*framed(native_id(Direction::Clientbound, "set_entity_data"), &body)
        );
    }

    #[test]
    fn a_tnt_minecarts_priming_event_is_renumbered() {
        use azalea::connection::PacketTranslator as _;
        let event = |entity: i32, id: u8| {
            let mut body = entity.to_be_bytes().to_vec();
            body.push(id);
            body
        };
        let native = native_id(Direction::Clientbound, "entity_event");
        for (h, protocol) in [(hop(), 774), (hop775(), 775)] {
            let wire = PacketTable::for_protocol(protocol).unwrap();
            let wire_id = |name| wire.id(Phase::Game, Direction::Clientbound, name).unwrap();
            let to_wire = |kind: EntityKind| {
                h.ids
                    .from_native
                    .map(IdSpace::EntityType, kind.to_u32() as i32)
                    .unwrap()
            };
            let mut t = Translator::for_protocol(protocol).unwrap();
            let mut cart = add_entity_bytes(to_wire(EntityKind::TntMinecart), 0);
            cart[0] = 12;
            let _ = t.inbound(
                ConnectionProtocol::Game,
                framed(wire_id("add_entity"), &cart),
            );
            let _ = t.inbound(
                ConnectionProtocol::Game,
                framed(
                    wire_id("add_entity"),
                    &add_entity_bytes(to_wire(EntityKind::Sheep), 0),
                ),
            );

            let sent = |t: &mut Translator, entity, id| {
                t.inbound(
                    ConnectionProtocol::Game,
                    framed(wire_id("entity_event"), &event(entity, id)),
                )
            };
            assert_eq!(
                &*sent(&mut t, 12, 10),
                &*framed(native, &event(12, 70)),
                "{protocol}: the cart"
            );
            assert_eq!(
                &*sent(&mut t, 11, 10),
                &*framed(native, &event(11, 10)),
                "{protocol}: the sheep"
            );
            assert_eq!(
                &*sent(&mut t, 13, 10),
                &*framed(native, &event(13, 10)),
                "{protocol}: nobody"
            );
            assert_eq!(
                &*sent(&mut t, 12, 3),
                &*framed(native, &event(12, 3)),
                "{protocol}: another event"
            );
        }
    }

    #[test]
    fn a_774_slimes_size_moves_two() {
        use azalea::connection::PacketTranslator as _;
        let wire = PacketTable::v1_21_11();
        let wire_id = |name| wire.id(Phase::Game, Direction::Clientbound, name).unwrap();
        let slime_774 = ids()
            .from_native
            .map(IdSpace::EntityType, EntityKind::Slime.to_u32() as i32)
            .unwrap();
        let mut t = Translator::for_protocol(774).unwrap();
        let _ = t.inbound(
            ConnectionProtocol::Game,
            framed(wire_id("add_entity"), &add_entity_bytes(slime_774, 0)),
        );
        let mut body = Vec::new();
        write_varint(&mut body, 11);
        body.extend_from_slice(&[0, 0, 1]);
        body.push(16);
        write_varint(&mut body, 1);
        write_varint(&mut body, 3);
        body.push(0xFF);
        assert_eq!(
            &*t.inbound(
                ConnectionProtocol::Game,
                framed(wire_id("set_entity_data"), &body)
            ),
            &*cube_data(11, 18)
        );
    }

    fn tags_body(registries: &[(&str, &str, Vec<i32>)]) -> Vec<u8> {
        let mut body = Vec::new();
        write_varint(&mut body, registries.len() as i32);
        for (registry, tag, entries) in registries {
            string(&mut body, registry);
            write_varint(&mut body, 1);
            string(&mut body, tag);
            write_varint(&mut body, entries.len() as i32);
            for id in entries {
                write_varint(&mut body, *id);
            }
        }
        body
    }

    #[test]
    fn tags_move_with_their_registries() {
        let wire = tags_body(&[
            ("minecraft:item", "minecraft:logs", vec![1, 26]),
            ("minecraft:worldgen/biome", "minecraft:is_ocean", vec![26]),
            (
                "minecraft:block_entity_type",
                "minecraft:beds",
                vec![25, 26],
            ),
        ]);
        let want = tags_body(&[
            ("minecraft:item", "minecraft:logs", vec![1, 65]),
            ("minecraft:worldgen/biome", "minecraft:is_ocean", vec![26]),
            ("minecraft:block_entity_type", "minecraft:beds", vec![25]),
        ]);
        assert_eq!(update_tags(ids775(), &wire).as_deref(), Some(&want[..]));
        assert!(update_tags(ids775(), &wire[..wire.len() - 1]).is_none());
    }

    #[test]
    fn configuration_tags_are_rewritten_and_moved() {
        let table = |t: &PacketTable| {
            t.id(Phase::Configuration, Direction::Clientbound, "update_tags")
                .expect("update_tags")
        };
        let (wire_id, id) = (table(PacketTable::v26_1_1()), table(PacketTable::native()));
        assert_eq!((wire_id, id), (13, 14));
        let wire = tags_body(&[("minecraft:item", "minecraft:logs", vec![26])]);
        let want = tags_body(&[("minecraft:item", "minecraft:logs", vec![65])]);
        let out = hop775().inbound(ConnectionProtocol::Configuration, framed(wire_id, &wire));
        assert_eq!(&*out, &framed(id, &want)[..]);
        let out = Hop::v776().inbound(ConnectionProtocol::Configuration, framed(10, &[7]));
        assert_eq!(&*out, &framed(11, &[7])[..], "store_cookie");
    }

    #[test]
    fn a_registry_name_finds_its_space() {
        assert_eq!(IdSpace::of_registry("item"), Some(IdSpace::Item));
        assert_eq!(
            IdSpace::of_registry("entity_type"),
            Some(IdSpace::EntityType)
        );
        assert_eq!(IdSpace::of_registry("worldgen/biome"), None);
        assert_eq!(IdSpace::of_registry("block_state"), None, "not a registry");
    }

    fn ids776() -> &'static Ids {
        &Hop::v776().ids
    }

    fn ids777() -> &'static Ids {
        &Hop::v777().ids
    }

    #[test]
    fn a_relative_move_packs_on_ground_into_its_properties() {
        let pos_rot = [0x2A, 0, 1, 0, 2, 0, 3, 0x10, 0x20, 1];
        let out = move_entity_pos_rot(ids776(), &pos_rot).unwrap();
        assert_eq!(&*out, &[0x2A, 1, 0, 1, 0, 2, 0, 3, 0x10, 0x20]);
        let out = move_entity_pos(ids776(), &[0x2A, 0, 1, 0, 2, 0, 3, 0]).unwrap();
        assert_eq!(&*out, &[0x2A, 0, 0, 1, 0, 2, 0, 3]);
        let out = move_entity_rot(ids776(), &[0x2A, 0x10, 0x20, 1]).unwrap();
        assert_eq!(&*out, &[0x2A, 1, 0x10, 0x20]);
    }

    #[test]
    fn a_position_sync_drops_its_delta_and_gains_a_path_type() {
        let mut body = vec![0x2A];
        body.extend_from_slice(&[1; 24]);
        body.extend_from_slice(&[2; 24]);
        body.extend_from_slice(&[3; 8]);
        body.push(1);
        let mut want = vec![0x2A, 0];
        want.extend_from_slice(&[1; 24]);
        want.extend_from_slice(&[3; 8]);
        want.push(1);
        assert_eq!(&*entity_position_sync(ids776(), &body).unwrap(), &want[..]);
    }

    #[test]
    fn a_stepped_move_gains_start_immediately_before_its_steps() {
        let linear = [0x2A, 1, 0, 1, 0, 2, 0, 3];
        assert_eq!(
            &*move_entity_pos_778(ids777(), &linear).unwrap(),
            &linear[..]
        );
        let stepped = [0x2A, 5, 1, 0, 1, 0, 2, 0, 3, 2, 0, 4, 0, 5, 0, 6];
        let want = [0x2A, 5, 0, 1, 0, 1, 0, 2, 0, 3, 2, 0, 4, 0, 5, 0, 6];
        assert_eq!(
            &*move_entity_pos_778(ids777(), &stepped).unwrap(),
            &want[..]
        );
        let mut stepped_rot = stepped.to_vec();
        stepped_rot.extend_from_slice(&[0x10, 0x20]);
        let mut want_rot = want.to_vec();
        want_rot.extend_from_slice(&[0x10, 0x20]);
        assert_eq!(
            &*move_entity_pos_rot_778(ids777(), &stepped_rot).unwrap(),
            &want_rot[..]
        );
        assert!(move_entity_pos_778(ids777(), &[0x2A, 5, 1]).is_none());
    }

    #[test]
    fn entity_position_sync_zeroes_the_head_field_on_old_wires() {
        let mut rotation = 1.5f32.to_be_bytes().to_vec();
        rotation.extend_from_slice(&(-2f32).to_be_bytes());
        let mut linear = vec![0x2A, 0];
        linear.extend_from_slice(&[1; 24]);
        linear.extend_from_slice(&rotation);
        linear.push(1);
        let mut want = vec![0x2A, 0];
        want.extend_from_slice(&[1; 24]);
        want.extend_from_slice(&rotation);
        want.extend_from_slice(&0f32.to_be_bytes());
        want.push(1);
        assert_eq!(
            &*entity_position_sync_778(ids777(), &linear).unwrap(),
            &want[..],
            "inserted head field is zeroed"
        );

        let mut stepped = vec![0x2A, 1, 2];
        stepped.extend_from_slice(&[2; 24]);
        stepped.push(3);
        stepped.extend_from_slice(&[4; 24]);
        stepped.push(4);
        stepped.extend_from_slice(&rotation);
        stepped.push(0);
        let mut want = vec![0x2A, 1, 2];
        want.extend_from_slice(&[2; 24]);
        want.push(3);
        want.extend_from_slice(&[4; 24]);
        want.push(4);
        want.push(0);
        want.extend_from_slice(&rotation);
        want.extend_from_slice(&0f32.to_be_bytes());
        want.push(0);
        assert_eq!(
            &*entity_position_sync_778(ids777(), &stepped).unwrap(),
            &want[..],
            "inserted head field is zeroed"
        );
    }

    #[test]
    fn a_light_mask_becomes_a_trimmed_byte_array() {
        let mut body = vec![5, 6, 2];
        body.extend_from_slice(&0x0102u64.to_be_bytes());
        body.extend_from_slice(&0u64.to_be_bytes());
        body.extend_from_slice(&[0, 0, 0, 1, 0]);
        let out = light_update(ids776(), &body).unwrap();
        assert_eq!(&*out, &[5, 6, 2, 0x02, 0x01, 0, 0, 0, 1, 0]);
    }

    #[test]
    fn a_777_light_mask_is_already_a_byte_array() {
        let body = [
            5, 6, 2, 0x02, 0x01, 0, 3, 0, 0, 1, 0, 9, 9,
        ];
        assert_eq!(&*light_update(ids777(), &body).unwrap(), &body[..]);
    }

    #[test]
    fn a_partial_chat_filter_mask_changes_encoding() {
        let mut body = vec![1];
        body.extend_from_slice(&[0; 16]);
        body.push(2);
        body.push(0);
        string(&mut body, "hi");
        body.extend_from_slice(&[0; 16]);
        body.push(0);
        body.push(0);
        let head = body.len();
        body.push(FILTER_PARTIALLY_FILTERED as u8);
        body.push(1);
        body.extend_from_slice(&0b101u64.to_be_bytes());
        body.extend_from_slice(&[9, 9]);
        let out = player_chat(ids776(), &body).unwrap();
        assert_eq!(&out[..head], &body[..head]);
        assert_eq!(&out[head..], &[2, 1, 0b101, 9, 9]);
    }

    #[test]
    fn the_previous_game_type_becomes_optional() {
        let spawn_info = |previous: u8| {
            let mut b = vec![0];
            string(&mut b, "minecraft:overworld");
            b.extend_from_slice(&[0; 8]);
            b.extend_from_slice(&[1, previous, 0, 0, 0, 0, 63]);
            b
        };
        let mut body = spawn_info(0xFF);
        body.push(3);
        let mut want = spawn_info(0);
        want.push(3);
        assert_eq!(&*respawn(ids776(), &body).unwrap(), &want[..]);
        let mut body = spawn_info(2);
        body.push(3);
        let mut want = spawn_info(3);
        want.push(3);
        assert_eq!(&*respawn(ids776(), &body).unwrap(), &want[..]);
    }

    #[test]
    fn a_spawn_info_loses_its_seed_and_debug_flag_in_778() {
        let _seed = WIRE_SEED_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        WIRE_SEED.store(0, Ordering::Relaxed);
        assert_eq!(wire_seed(), None, "nothing stashed yet");
        let mut body = vec![0];
        string(&mut body, "minecraft:overworld");
        body.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        body.extend_from_slice(&[2, 3, 0xEE, 1, 0]);
        write_varint(&mut body, 7);
        write_varint(&mut body, 63);
        body.push(3);
        let mut want = vec![0];
        string(&mut want, "minecraft:overworld");
        want.extend_from_slice(&[2, 3, 1, 0]);
        write_varint(&mut want, 7);
        write_varint(&mut want, 63);
        want.push(3);
        assert_eq!(&*respawn_778(ids777(), &body).unwrap(), &want[..]);
        assert_eq!(
            wire_seed(),
            Some(i64::from_be_bytes([1, 2, 3, 4, 5, 6, 7, 8])),
            "the stripped seed is stashed for translated sessions"
        );

        let head = login_head();
        let mut body = head.clone();
        body.push(1);
        let out = login(ids775(), &body).expect("a whole login");
        let out = login_777(ids775(), &out).expect("a whole 26.2 login");
        let stripped = login_778(ids777(), &out).expect("a whole 778 login");
        assert_eq!(stripped.len(), out.len() - 9);
        let seed_at = out
            .windows(8)
            .position(|w| w == 123i64.to_be_bytes().as_slice())
            .expect("the seed");
        let mut want = out[..seed_at].to_vec();
        want.extend_from_slice(&out[seed_at + 8..seed_at + 10]);
        want.extend_from_slice(&out[seed_at + 11..]);
        assert_eq!(&*stripped, &want[..]);
        assert_eq!(
            wire_seed(),
            Some(123),
            "the login chain stashes its seed too"
        );
    }

    #[test]
    fn a_transfer_gains_an_empty_properties_map() {
        let mut body = Vec::new();
        string(&mut body, "example.com");
        write_varint(&mut body, 25565);
        let out = transfer_778(ids777(), &body).expect("a whole transfer");
        let mut want = body.clone();
        want.push(0);
        assert_eq!(&*out, &want[..]);
        assert!(transfer_778(ids777(), &body[..body.len() - 1]).is_none());

        let id = PacketTable::native()
            .id(Phase::Configuration, Direction::Clientbound, "transfer")
            .expect("778 has a configuration transfer");
        let out = Hop::v777().inbound(ConnectionProtocol::Configuration, framed(id, &body));
        assert_eq!(&*out, &framed(id, &want)[..]);
    }

    #[test]
    fn a_debug_entity_paths_update_gains_a_stuck_countdown() {
        let mut body = vec![42, 5, 1, 0xAA, 0xBB];
        let out = debug_entity_value_778(ids777(), &body).unwrap();
        body.push(0);
        assert_eq!(&*out, &body[..]);
        let absent = [42, 5, 0];
        assert_eq!(
            &*debug_entity_value_778(ids777(), &absent).unwrap(),
            &absent[..]
        );
        let other = [42, 3, 1, 0xAA];
        assert_eq!(
            &*debug_entity_value_778(ids777(), &other).unwrap(),
            &other[..]
        );
        assert!(debug_entity_value_778(ids777(), &[42, 5]).is_none());
    }

    #[test]
    fn a_swing_becomes_a_swing_animation_and_the_rest_renumber() {
        let swing = Hop::v776().watched.swing_animation;
        let (id, body) = animate(swing, &[0x2A, ANIMATE_SWING_OFF]).unwrap();
        assert_eq!(id, Some(swing));
        assert_eq!(
            &*body,
            &[0x2A, 1, SWING_WHACK as u8, SWING_DEFAULT_TICKS as u8]
        );
        let (id, body) = animate(swing, &[0x2A, ANIMATE_MAGIC_CRIT]).unwrap();
        assert_eq!(id, None);
        assert_eq!(&*body, &[0x2A, 2]);
    }

    #[test]
    fn a_command_argument_type_moves_to_its_778_kind() {
        let mut body = vec![1, 0x02 | 0x10, 0];
        string(&mut body, "who");
        body.extend_from_slice(&[5, 1]);
        string(&mut body, "minecraft:ask_server");
        body.push(0);
        let out = commands_778(ids777(), &body).unwrap();
        let mut want = vec![1, 0x02 | 0x10, 0];
        string(&mut want, "who");
        want.extend_from_slice(&[42, 0, 0]);
        assert_eq!(&*out, &want[..]);

        let mut body = vec![2, 2, 0];
        string(&mut body, "delay");
        body.push(43);
        body.extend_from_slice(&20i32.to_be_bytes());
        body.extend_from_slice(&[2, 0]);
        string(&mut body, "pos");
        body.push(10);
        body.push(0);
        let out = commands_778(ids777(), &body).unwrap();
        let mut want = vec![2, 2, 0];
        string(&mut want, "delay");
        want.push(58);
        want.push(1);
        want.extend_from_slice(&20i32.to_be_bytes());
        want.extend_from_slice(&[2, 0]);
        string(&mut want, "pos");
        want.extend_from_slice(&[61, 1, 0]);
        assert_eq!(&*out, &want[..]);

        let mut body = vec![1, 0x02 | 0x10, 0];
        string(&mut body, "who");
        body.push(56);
        string(&mut body, "minecraft:ask_server");
        body.push(0);
        let out = commands_778(ids776(), &body).unwrap();
        let mut want = vec![1, 0x02 | 0x10, 0];
        string(&mut want, "who");
        want.extend_from_slice(&[59, 0, 0]);
        assert_eq!(&*out, &want[..]);

        for suggestion in ["minecraft:literal", "minecraft:no_such_suggestion"] {
            let mut body = vec![1, 0x02 | 0x10, 0];
            string(&mut body, "who");
            body.push(5);
            body.push(0);
            string(&mut body, suggestion);
            body.push(0);
            let out = commands_778(ids777(), &body).unwrap();
            let mut want = vec![1, 0x02 | 0x10, 0];
            string(&mut want, "who");
            want.extend_from_slice(&[62, 0, 0]);
            assert_eq!(&*out, &want[..], "{suggestion} falls back to ask_server");
        }
        let mut body = vec![1, 2, 0];
        string(&mut body, "who");
        body.push(62);
        body.push(0);
        assert!(commands_778(ids777(), &body).is_none());
    }

    #[test]
    fn pot_sherds_become_templates_and_a_brick_side_is_empty() {
        let brick = ids776()
            .from_native
            .map(
                IdSpace::Item,
                azalea_registry::builtin::ItemKind::Brick.to_u32() as i32,
            )
            .unwrap();
        let mut wire = Vec::new();
        write_varint(&mut wire, 2);
        write_varint(&mut wire, 25);
        write_varint(&mut wire, brick);
        let out = walked(ids776(), Way::In, DataComponentKind::PotDecorations, &wire);
        assert_eq!(out, [1, 37, 1, 0, 0, 0, 0, 0]);
        let back = walked(ids776(), Way::Out, DataComponentKind::PotDecorations, &out);
        let mut want = vec![4, 25];
        for _ in 0..3 {
            write_varint(&mut want, brick);
        }
        assert_eq!(back, want);
    }

    #[test]
    fn an_inline_trim_material_becomes_a_palette_id() {
        let description = [8u8, 0, 1, b'x'];
        let mut wire = vec![0];
        string(&mut wire, "iron");
        wire.push(1);
        string(&mut wire, "minecraft:iron");
        string(&mut wire, "iron_darker");
        wire.extend_from_slice(&description);
        let mut want = vec![0];
        string(&mut want, "minecraft:trim/iron");
        want.extend_from_slice(&description);
        let mut out = Vec::new();
        trim_material(Way::In, &mut Reader::new(&wire), &mut out).unwrap();
        assert_eq!(out, want);
        let mut back = Vec::new();
        trim_material(Way::Out, &mut Reader::new(&want), &mut back).unwrap();
        let mut plain = vec![0];
        string(&mut plain, "iron");
        plain.push(0);
        plain.extend_from_slice(&description);
        assert_eq!(back, plain);
    }

    #[test]
    fn a_trim_material_entry_gets_a_palette_id() {
        use simdnbt::owned::{NbtCompound, NbtTag};
        let mut overrides = NbtCompound::new();
        overrides.insert("minecraft:iron", "iron_darker");
        let mut material = NbtCompound::new();
        material.insert("asset_name", "iron");
        material.insert("override_armor_assets", NbtTag::Compound(overrides));
        let packet = ClientboundRegistryData {
            registry_id: Identifier::new("minecraft:trim_material"),
            entries: vec![
                (
                    Identifier::new("minecraft:iron"),
                    Some(NbtTag::Compound(material)),
                ),
                (Identifier::new("minecraft:gold"), None),
            ],
        };
        let mut body = Vec::new();
        packet.azalea_write(&mut body).unwrap();
        let out = registry_data(ids776(), &body).expect("rewritten");
        let out = ClientboundRegistryData::azalea_read(&mut std::io::Cursor::new(&*out)).unwrap();
        let Some(NbtTag::Compound(iron)) = &out.entries[0].1 else {
            panic!("iron lost its data");
        };
        assert_eq!(
            iron.string("palette_id")
                .map(|s| s.to_str().into_owned())
                .as_deref(),
            Some("minecraft:trim/iron")
        );
        assert!(!iron.contains("asset_name"));
        assert!(!iron.contains("override_armor_assets"));
        assert!(out.entries[1].1.is_none());
    }

    #[test]
    fn a_random_teleport_gains_directional_particles() {
        let mut wire = vec![1, CONSUME_TELEPORT_RANDOMLY as u8];
        wire.extend_from_slice(&16f32.to_be_bytes());
        let out = walked(ids776(), Way::In, DataComponentKind::DeathProtection, &wire);
        let mut want = wire.clone();
        want.push(1);
        assert_eq!(out, want);
        assert_eq!(
            walked(
                ids776(),
                Way::Out,
                DataComponentKind::DeathProtection,
                &want
            ),
            wire
        );
    }

    #[test]
    fn a_map_color_is_left_out() {
        let mut wire = vec![1];
        write_varint(&mut wire, 25);
        wire.extend_from_slice(&[1, 0, 45, 0, 0, 0, 7]);
        let out = translated(|r, out| item_stack(ids776(), r, out), &wire);
        assert_eq!(out, [1, 37, 0, 0]);
    }

    #[test]
    fn serverbound_layouts_go_back_to_26_2() {
        let mut accept = vec![7];
        accept.extend_from_slice(&[0; 3 * 8 + 2 * 4]);
        assert_eq!(&*accept_teleportation(ids776(), &accept).unwrap(), &[7]);
        assert_eq!(&*punch(ids776(), &[]).unwrap(), &[0]);
        assert_eq!(&*player_action(ids776(), &[1, 9]).unwrap(), &[] as &[u8]);
        assert_eq!(&*player_action(ids776(), &[8, 9]).unwrap(), &[7, 9], "stab");
        assert_eq!(&*player_action(ids776(), &[0, 9]).unwrap(), &[0, 9]);
        assert_eq!(
            &*player_action_778(ids776(), &[7, 9]).unwrap(),
            &[] as &[u8]
        );
        assert_eq!(
            &*player_action_778(ids776(), &[8, 9]).unwrap(),
            &[7, 9],
            "swap"
        );
        assert_eq!(
            &*player_action_778(ids776(), &[9, 9]).unwrap(),
            &[8, 9],
            "stab"
        );
        assert_eq!(&*player_action_778(ids776(), &[0, 9]).unwrap(), &[0, 9]);
        let mut sign = vec![0; 8];
        for line in ["a", "b", "c", "d"] {
            string(&mut sign, line);
        }
        sign.push(1);
        let mut want = vec![0; 8];
        want.push(1);
        want.extend_from_slice(&sign[8..sign.len() - 1]);
        assert_eq!(&*sign_update(ids776(), &sign).unwrap(), &want[..]);
    }

    #[test]
    fn a_punch_is_a_main_hand_swing_on_the_wire() {
        let h = Hop::v776();
        let out = h.outbound(
            ConnectionProtocol::Game,
            framed(native_serverbound("punch"), &[]),
        );
        let swing = PacketTable::v26_2()
            .id(Phase::Game, Direction::Serverbound, "swing")
            .unwrap();
        assert_eq!(&*out, &framed(swing, &[0])[..]);
        let change = framed(
            native_serverbound("player_action"),
            &[1, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0],
        );
        assert!(h.outbound(ConnectionProtocol::Game, change).is_empty());

        let stab = framed(native_serverbound("player_action"), &[9, 0]);
        let out = h.outbound(ConnectionProtocol::Game, stab);
        let mut r = Reader::new(&out);
        r.varint();
        assert_eq!(r.varint(), Some(7), "stab on a 776 wire");
        let cancel = framed(native_serverbound("player_action"), &[7, 0]);
        assert!(h.outbound(ConnectionProtocol::Game, cancel).is_empty());

        let h7 = Hop::v777();
        let out = h7.outbound(
            ConnectionProtocol::Game,
            framed(native_serverbound("player_action"), &[9, 0]),
        );
        let mut r = Reader::new(&out);
        r.varint();
        assert_eq!(r.varint(), Some(8), "stab on a 777 wire");
    }
}
