use std::sync::OnceLock;

use azalea_protocol::packets::config::ClientboundConfigPacket;
use azalea_protocol::packets::game::ClientboundGamePacket;
use azalea_protocol::packets::login::ClientboundLoginPacket;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Phase {
    Login,
    Config,
    Game,
}

impl Phase {
    pub(crate) fn after(self, class: Class) -> Phase {
        match class {
            Class::LoginFinished => Phase::Config,
            Class::FinishConfig => Phase::Game,
            Class::StartConfig => Phase::Config,
            _ => self,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Class {
    Pass,
    Drop,
    Transient,
    LoginFinished,
    FinishConfig,
    StartConfig,
    Login,
    Respawn,
    Abilities,
    PlayerPosition,
    GameEvent,
    ChunkLoad,
    ChunkForget,
    BlockAt,
    SectionAt,
    LightAt,
    Disconnect,
    Bundle,
}

pub(crate) struct Classes {
    login: Box<[Class]>,
    config: Box<[Class]>,
    game: Box<[Class]>,
}

impl Classes {
    #[inline]
    pub(crate) fn of(&self, phase: Phase, id: u32) -> Class {
        let table = match phase {
            Phase::Login => &self.login,
            Phase::Config => &self.config,
            Phase::Game => &self.game,
        };
        table.get(id as usize).copied().unwrap_or(Class::Drop)
    }

    #[inline]
    pub(crate) fn frame(&self, phase: Phase, frame: &[u8]) -> (Class, usize) {
        match read_varint(frame) {
            Some((id, len)) => (self.of(phase, id), len),
            None => (Class::Drop, frame.len()),
        }
    }
}

pub(crate) fn classes() -> &'static Classes {
    static TABLES: OnceLock<Classes> = OnceLock::new();
    TABLES.get_or_init(|| Classes {
        login: ClientboundLoginPacket::NAMES
            .iter()
            .map(|n| login(n))
            .collect(),
        config: ClientboundConfigPacket::NAMES
            .iter()
            .map(|n| config(n))
            .collect(),
        game: ClientboundGamePacket::NAMES
            .iter()
            .map(|n| game(n))
            .collect(),
    })
}

pub(crate) fn id_of(phase: Phase, name: &str) -> Option<u32> {
    let names = match phase {
        Phase::Login => ClientboundLoginPacket::NAMES,
        Phase::Config => ClientboundConfigPacket::NAMES,
        Phase::Game => ClientboundGamePacket::NAMES,
    };
    names.iter().position(|n| *n == name).map(|i| i as u32)
}

fn login(name: &str) -> Class {
    match name {
        "login_finished" => Class::LoginFinished,
        _ => Class::Drop,
    }
}

fn config(name: &str) -> Class {
    match name {
        "finish_configuration" => Class::FinishConfig,
        "disconnect" => Class::Disconnect,
        "code_of_conduct"
        | "show_dialog"
        | "clear_dialog"
        | "transfer"
        | "resource_pack_push"
        | "resource_pack_pop"
        | "cookie_request"
        | "store_cookie"
        | "custom_payload"
        | "custom_report_details"
        | "server_links"
        | "keep_alive"
        | "ping" => Class::Drop,
        _ => Class::Pass,
    }
}

fn game(name: &str) -> Class {
    match name {
        "bundle_delimiter" => Class::Bundle,
        "start_configuration" => Class::StartConfig,
        "login" => Class::Login,
        "respawn" => Class::Respawn,
        "player_abilities" => Class::Abilities,
        "player_position" => Class::PlayerPosition,
        "game_event" => Class::GameEvent,
        "level_chunk_with_light" => Class::ChunkLoad,
        "forget_level_chunk" => Class::ChunkForget,
        "block_update" | "block_entity_data" => Class::BlockAt,
        "section_blocks_update" => Class::SectionAt,
        "light_update" => Class::LightAt,
        "disconnect" => Class::Disconnect,
        "set_health"
        | "set_experience"
        | "container_close"
        | "container_set_content"
        | "container_set_data"
        | "container_set_slot"
        | "open_screen"
        | "open_book"
        | "mount_screen_open"
        | "set_camera"
        | "set_held_slot"
        | "set_player_inventory"
        | "set_cursor_item"
        | "player_combat_kill"
        | "player_combat_enter"
        | "player_combat_end"
        | "award_stats"
        | "recipe_book_add"
        | "recipe_book_remove"
        | "recipe_book_settings"
        | "place_ghost_recipe"
        | "update_advancements"
        | "select_advancements_tab"
        | "merchant_offers"
        | "open_sign_editor"
        | "player_look_at"
        | "player_rotation"
        | "move_vehicle"
        | "transfer"
        | "cookie_request"
        | "store_cookie"
        | "resource_pack_push"
        | "resource_pack_pop"
        | "show_dialog"
        | "clear_dialog"
        | "custom_payload"
        | "custom_report_details"
        | "server_links"
        | "cooldown"
        | "command_suggestions"
        | "custom_chat_completions"
        | "tag_query"
        | "keep_alive"
        | "ping"
        | "pong_response"
        | "low_disk_space_warning"
        | "debug_block_value"
        | "debug_chunk_value"
        | "debug_entity_value"
        | "debug_event"
        | "debug_sample"
        | "game_test_highlight_pos"
        | "test_instance_block_status" => Class::Drop,
        "sound"
        | "sound_entity"
        | "stop_sound"
        | "level_particles"
        | "level_event"
        | "animate"
        | "swing_animation"
        | "hurt_animation"
        | "damage_event"
        | "explode"
        | "block_destruction"
        | "take_item_entity"
        | "add_transient_block" => Class::Transient,
        _ => Class::Pass,
    }
}

#[inline]
pub(crate) fn read_varint(bytes: &[u8]) -> Option<(u32, usize)> {
    let mut value = 0u32;
    for (i, &b) in bytes.iter().take(5).enumerate() {
        value |= u32::from(b & 0x7f) << (7 * i);
        if b & 0x80 == 0 {
            return Some((value, i + 1));
        }
    }
    None
}

#[inline]
pub(crate) fn write_varint(out: &mut Vec<u8>, mut value: u32) {
    loop {
        if value < 0x80 {
            out.push(value as u8);
            return;
        }
        out.push((value as u8 & 0x7f) | 0x80);
        value >>= 7;
    }
}

#[inline]
pub(crate) fn chunk_of(class: Class, body: &[u8]) -> Option<(i32, i32)> {
    let long = |b: &[u8]| {
        b.get(..8)
            .map(|s| i64::from_be_bytes(s.try_into().unwrap()))
    };
    match class {
        Class::ChunkLoad => {
            let x = i32::from_be_bytes(body.get(0..4)?.try_into().ok()?);
            let z = i32::from_be_bytes(body.get(4..8)?.try_into().ok()?);
            Some((x, z))
        }
        Class::ChunkForget => {
            long(body).map(|v| (v as u64 as u32 as i32, (v as u64 >> 32) as u32 as i32))
        }
        Class::BlockAt => {
            long(body).map(|v| ((v >> 38) as i32 >> 4, ((v << 26) >> 38) as i32 >> 4))
        }
        Class::SectionAt => long(body).map(|v| ((v >> 42) as i32, ((v << 22) >> 42) as i32)),
        Class::LightAt => {
            let (x, n) = read_varint(body)?;
            let (z, _) = read_varint(&body[n..])?;
            Some((x as i32, z as i32))
        }
        _ => None,
    }
}
