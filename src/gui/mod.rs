use crate::renderer::clouds::CloudStatus;

pub mod accountlist;
pub mod advancements;
#[cfg(feature = "asset_download")]
pub mod assetdownload;
#[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
pub mod assetexport;
#[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
pub mod assetimport;
pub mod atlas;
pub mod atlas_writes;
pub mod banner_icons;
#[cfg(feature = "online_mode")]
pub mod bannotice;
#[cfg(feature = "benchmark_feature")]
pub mod benchmark;
pub mod book;
pub mod chat;
pub mod clickevent;
#[cfg(feature = "click_gui")]
pub mod clickgui;
pub mod command_block;
pub mod command_history;
pub mod configphase;
pub mod confirmcommand;
pub mod confirmlink;
pub mod container;
pub mod creative;
pub mod credits;
pub mod death;
pub(crate) mod debug_location;
pub mod dialog;
pub mod disconnected;
pub mod draw;
pub(crate) mod drops;
#[cfg(explore_modrinth)]
pub mod explore_packs;
pub mod focus;
pub mod gamemode_switcher;
#[cfg(feature = "gamepad")]
pub mod gamepad_menu;
#[cfg(all(feature = "mobile_ui", target_os = "android"))]
pub mod gyro_menu;
pub mod health;
pub mod hud;
#[cfg(feature = "hud_editor")]
pub mod hud_editor;
pub mod hud_layout;
pub mod keybinds;
#[cfg(feature = "lan_discovery")]
pub mod lan;
#[cfg(feature = "asset_download")]
pub mod language;
pub mod level_loading;
pub mod logexport;
#[cfg(lua_mods)]
pub mod lua_list;
pub mod map_view;
pub mod menu;
#[cfg(lua_mods)]
pub mod mod_images;
pub mod multiplayer;
pub mod networking;
#[cfg(feature = "audio")]
pub mod now_playing;
pub mod op_blocks;
pub mod options;
pub mod overlay_mask;
#[cfg(any(resource_packs, feature = "shader_support"))]
pub mod packdrop;
#[cfg(any(resource_packs, feature = "shader_support", singleplayer))]
#[cfg_attr(not(any(resource_packs, singleplayer)), allow(dead_code))]
mod packlist;
pub mod painter;
pub mod pause;
pub mod ping;
#[cfg(feature = "skins")]
pub mod player_faces;
pub mod pool;
pub mod profile;
pub mod puppet;
pub mod recipe_book;
pub mod recipe_book_ghost;
pub mod render;
#[cfg(feature = "replay")]
pub mod replays;
#[cfg(resource_packs)]
pub mod resourcepacks;
pub mod screen_effects;
pub mod screens;
#[cfg(self_update)]
pub mod selfupdate;
pub mod serverlist;
pub mod serverpack;
#[cfg(feature = "shader_support")]
pub mod shaderpacks;
pub mod sign_edit;
pub mod signedchat;
#[cfg(eagler_skins)]
pub mod skinpick;
pub mod sleep;
pub mod slots;
pub mod spectator_menu;
pub mod stand;
pub mod stats;
#[cfg(feature = "audio")]
pub mod subtitles;
pub mod suggestions;
pub mod tablist;
pub mod title;
pub mod toast;
pub mod tooltip;
#[cfg(feature = "mobile_ui")]
pub mod touchchoice;
#[cfg(feature = "tutorial")]
pub mod tutorial;
#[cfg(all(feature = "update_checker", not(target_arch = "wasm32")))]
pub mod updatecheck;
#[cfg(voice_chat)]
pub mod voice_chat;
pub mod waypoint_style;
pub mod widgets;
pub mod winscreen;
pub mod world_options;
#[cfg(singleplayer)]
pub mod worlds;

use bevy::prelude::*;

use crate::session::{ContainerKind, Gamemode, SlotStack};
pub use render::{GuiInput, GuiPlugin};

#[inline]
pub fn keyboard_elsewhere() -> bool {
    let focused: &[bool] = &[];
    focused.contains(&true)
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    #[default]
    None,
    Title,
    #[cfg(feature = "asset_download")]
    AssetDownload,
    #[cfg(self_update)]
    SelfUpdate,
    #[cfg(all(feature = "update_checker", not(target_arch = "wasm32")))]
    UpdateCheck,
    #[cfg(feature = "mobile_ui")]
    TouchChoice,
    #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
    AssetImport,
    Accounts,
    EditProfile,
    Credits,
    #[cfg(feature = "asset_download")]
    Language,
    #[cfg(feature = "online_mode")]
    AddAccount,
    #[cfg(feature = "online_mode")]
    MicrosoftLogin,
    #[cfg(feature = "online_mode")]
    BanNotice,
    Multiplayer,
    ManageServer,
    DirectConnect,
    #[cfg(feature = "replay")]
    Replays,
    #[cfg(singleplayer)]
    SelectWorld,
    #[cfg(all(singleplayer, target_arch = "wasm32"))]
    WorldLibraryInstall,
    #[cfg(singleplayer)]
    WorldDataPrompt,
    #[cfg(singleplayer)]
    CreateWorld,
    #[cfg(singleplayer)]
    EditWorld,
    #[cfg(singleplayer)]
    WorldGameRules,
    #[cfg(singleplayer)]
    WorldExperiments,
    #[cfg(singleplayer)]
    WorldDataPacks,
    #[cfg(singleplayer)]
    WorldFlat,
    #[cfg(singleplayer)]
    WorldBuffet,
    #[cfg(singleplayer)]
    WorldOptimize,
    #[cfg(singleplayer)]
    WorldBackupConfirm,
    #[cfg(singleplayer)]
    #[allow(
        dead_code,
        reason = "nothing opens it; `WorldOptions` has its controls"
    )]
    MultiplayerOptions,
    #[cfg(singleplayer)]
    InWorldGameRules,
    #[cfg(singleplayer)]
    SavingLevel,
    #[cfg(any(feature = "eagler", target_arch = "wasm32"))]
    CustomProxy,
    Disconnected,
    Pause,
    WorldOptions,
    Options,
    VideoSettings,
    #[cfg(feature = "render_lod")]
    LodOptions,
    Controls,
    MouseSettings,
    #[cfg(feature = "gamepad")]
    GamepadSettings,
    #[cfg(all(feature = "mobile_ui", target_os = "android"))]
    GyroSettings,
    #[cfg(feature = "mobile_ui")]
    TouchLayout,
    GameSettings,
    ManageStorage,
    #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
    ExportAssets,
    ExportLog,
    Networking,
    #[cfg(feature = "benchmark_feature")]
    Benchmark,
    #[cfg(feature = "audio")]
    AudioSettings,
    #[cfg(resource_packs)]
    ResourcePacks,
    #[cfg(explore_modrinth)]
    ExplorePacks,
    #[cfg(feature = "shader_support")]
    ShaderPacks,
    #[cfg(feature = "shader_support")]
    ShaderOptions,
    Dialog,
    Advancements,
    Statistics,

    Inventory,
    Creative,

    Container(ContainerKind),

    CommandBlock,
    StructureBlock,
    JigsawBlock,
    TestBlock,
    TestInstanceBlock,
    SignEdit,
    BookView,
    BookEdit,
    BookSign,
    Chat,
    Sleep,
    Death,
    SignedChatPrompt,
    ServerPackPrompt,
    WinGame,
    CodeOfConduct,
    Reconfiguring,
    LevelLoading,
    GameModeSwitcher,

    #[cfg(feature = "click_gui")]
    ClickGui,

    #[cfg(feature = "hud_editor")]
    HudEditor,

    #[cfg(lua_mods)]
    LuaList,
    #[cfg(voice_chat)]
    VoiceChat,
    #[cfg(feature = "replay")]
    ReplayControls,
}

impl Screen {
    pub fn is_open(self) -> bool {
        self != Screen::None
    }

    pub fn is_replay_controls(self) -> bool {
        #[cfg(feature = "replay")]
        {
            self == Screen::ReplayControls
        }
        #[cfg(not(feature = "replay"))]
        {
            false
        }
    }

    pub fn is_voice_chat(self) -> bool {
        #[cfg(voice_chat)]
        {
            self == Screen::VoiceChat
        }
        #[cfg(not(voice_chat))]
        {
            false
        }
    }

    pub fn is_modal(self) -> bool {
        matches!(self, Screen::Inventory | Screen::Creative) || self.is_container()
    }

    pub fn is_container(self) -> bool {
        matches!(self, Screen::Container(_))
    }

    pub fn is_menu(self) -> bool {
        match self {
            Screen::Title
            | Screen::Multiplayer
            | Screen::ManageServer
            | Screen::DirectConnect
            | Screen::Accounts
            | Screen::EditProfile
            | Screen::Credits
            | Screen::Disconnected
            | Screen::LevelLoading => true,
            #[cfg(feature = "asset_download")]
            Screen::AssetDownload | Screen::Language => true,
            #[cfg(any(feature = "eagler", target_arch = "wasm32"))]
            Screen::CustomProxy => true,
            #[cfg(feature = "replay")]
            Screen::Replays => true,
            #[cfg(singleplayer)]
            Screen::SavingLevel => true,
            #[cfg(self_update)]
            Screen::SelfUpdate => true,
            #[cfg(all(feature = "update_checker", not(target_arch = "wasm32")))]
            Screen::UpdateCheck => true,
            #[cfg(feature = "mobile_ui")]
            Screen::TouchChoice => true,
            #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
            Screen::AssetImport => true,
            #[cfg(feature = "online_mode")]
            Screen::AddAccount | Screen::MicrosoftLogin | Screen::BanNotice => true,
            #[cfg(singleplayer)]
            _ if self.is_world_menu() => true,
            _ => false,
        }
    }

    pub fn is_local_overlay(self) -> bool {
        match self {
            Screen::Dialog
            | Screen::Advancements
            | Screen::Statistics
            | Screen::GameModeSwitcher => true,
            #[cfg(voice_chat)]
            Screen::VoiceChat => true,
            #[cfg(feature = "replay")]
            Screen::ReplayControls => true,
            #[cfg(lua_mods)]
            Screen::LuaList => true,
            #[cfg(feature = "hud_editor")]
            Screen::HudEditor => true,
            #[cfg(feature = "click_gui")]
            Screen::ClickGui => true,
            _ => false,
        }
    }

    pub fn is_options(self) -> bool {
        match self {
            Screen::Options
            | Screen::VideoSettings
            | Screen::Controls
            | Screen::MouseSettings
            | Screen::GameSettings
            | Screen::ManageStorage
            | Screen::ExportLog
            | Screen::Networking => true,
            #[cfg(feature = "shader_support")]
            Screen::ShaderPacks | Screen::ShaderOptions => true,
            #[cfg(feature = "audio")]
            Screen::AudioSettings => true,
            #[cfg(resource_packs)]
            Screen::ResourcePacks => true,
            #[cfg(explore_modrinth)]
            Screen::ExplorePacks => true,
            #[cfg(feature = "mobile_ui")]
            Screen::TouchLayout => true,
            #[cfg(feature = "gamepad")]
            Screen::GamepadSettings => true,
            #[cfg(all(feature = "mobile_ui", target_os = "android"))]
            Screen::GyroSettings => true,
            #[cfg(feature = "render_lod")]
            Screen::LodOptions => true,
            #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
            Screen::ExportAssets => true,
            #[cfg(feature = "benchmark_feature")]
            Screen::Benchmark => true,
            _ => false,
        }
    }

    pub fn chat_open(self) -> bool {
        matches!(self, Screen::Chat | Screen::Sleep)
    }

    pub fn is_op_block_editor(self) -> bool {
        matches!(
            self,
            Screen::StructureBlock
                | Screen::JigsawBlock
                | Screen::TestBlock
                | Screen::TestInstanceBlock
        )
    }

    #[cfg(singleplayer)]
    pub fn pauses_local_world(self) -> bool {
        self.is_options()
            || matches!(
                self,
                Screen::Pause
                    | Screen::Advancements
                    | Screen::Statistics
                    | Screen::Credits
                    | Screen::WorldOptions
                    | Screen::InWorldGameRules
            )
    }

    #[cfg(singleplayer)]
    fn is_world_menu(self) -> bool {
        #[cfg(target_arch = "wasm32")]
        if self == Screen::WorldLibraryInstall {
            return true;
        }
        matches!(
            self,
            Screen::SelectWorld
                | Screen::WorldDataPrompt
                | Screen::CreateWorld
                | Screen::EditWorld
                | Screen::WorldGameRules
                | Screen::WorldExperiments
                | Screen::WorldDataPacks
                | Screen::WorldFlat
                | Screen::WorldBuffet
                | Screen::WorldOptimize
                | Screen::WorldBackupConfirm
        )
    }

    pub fn tab_navigates(self) -> bool {
        match self {
            Screen::Container(ContainerKind::Lectern)
            | Screen::Title
            | Screen::Pause
            | Screen::WorldOptions
            | Screen::Multiplayer
            | Screen::ManageServer
            | Screen::DirectConnect
            | Screen::Accounts
            | Screen::EditProfile
            | Screen::Credits
            | Screen::Disconnected
            | Screen::Death
            | Screen::SignedChatPrompt
            | Screen::ServerPackPrompt
            | Screen::Dialog
            | Screen::Advancements
            | Screen::Statistics
            | Screen::CodeOfConduct
            | Screen::Reconfiguring
            | Screen::LevelLoading
            | Screen::StructureBlock
            | Screen::JigsawBlock
            | Screen::TestBlock
            | Screen::TestInstanceBlock => true,
            #[cfg(voice_chat)]
            Screen::VoiceChat => true,
            #[cfg(feature = "replay")]
            Screen::Replays => true,
            #[cfg(any(feature = "eagler", target_arch = "wasm32"))]
            Screen::CustomProxy => true,
            #[cfg(singleplayer)]
            Screen::MultiplayerOptions | Screen::InWorldGameRules => true,
            #[cfg(feature = "asset_download")]
            Screen::AssetDownload | Screen::Language => true,
            #[cfg(self_update)]
            Screen::SelfUpdate => true,
            #[cfg(all(feature = "update_checker", not(target_arch = "wasm32")))]
            Screen::UpdateCheck => true,
            #[cfg(feature = "mobile_ui")]
            Screen::TouchChoice => true,
            #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
            Screen::AssetImport => true,
            #[cfg(feature = "online_mode")]
            Screen::AddAccount | Screen::MicrosoftLogin | Screen::BanNotice => true,
            #[cfg(singleplayer)]
            _ if self.is_world_menu() => true,
            _ => self.is_options(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum TouchMovement {
    Buttons,
    Joystick,
    #[default]
    PadStick,
    BedrockDpad,
    BedrockJoystick,
}

impl TouchMovement {
    pub const ALL: [TouchMovement; 5] = [
        TouchMovement::Buttons,
        TouchMovement::Joystick,
        TouchMovement::PadStick,
        TouchMovement::BedrockDpad,
        TouchMovement::BedrockJoystick,
    ];

    #[cfg(feature = "mobile_ui")]
    pub fn caption(self) -> &'static str {
        match self {
            TouchMovement::Buttons => crate::lang::tr!("options_screen.movement.buttons"),
            TouchMovement::Joystick => crate::lang::tr!("options_screen.movement.joystick"),
            TouchMovement::PadStick => crate::lang::tr!("options_screen.movement.pad_joystick"),
            TouchMovement::BedrockDpad => crate::lang::tr!("options_screen.movement.bedrock_dpad"),
            TouchMovement::BedrockJoystick => {
                crate::lang::tr!("options_screen.movement.bedrock_joystick")
            }
        }
    }

    pub fn serialized_name(self) -> &'static str {
        match self {
            TouchMovement::Buttons => "buttons",
            TouchMovement::Joystick => "joystick",
            TouchMovement::PadStick => "pad_joystick",
            TouchMovement::BedrockDpad => "bedrock_dpad",
            TouchMovement::BedrockJoystick => "bedrock_joystick",
        }
    }

    pub fn from_saved(name: &str) -> Option<TouchMovement> {
        match name {
            "bedrock" => Some(TouchMovement::BedrockDpad),
            _ => TouchMovement::from_serialized_name(name),
        }
    }

    #[cfg(feature = "mobile_ui")]
    pub fn bedrock(self) -> Option<crate::mobile::bedrock::Scheme> {
        use crate::mobile::bedrock::Scheme;
        match self {
            TouchMovement::BedrockDpad => Some(Scheme::Dpad),
            TouchMovement::BedrockJoystick => Some(Scheme::Joystick),
            TouchMovement::Buttons | TouchMovement::Joystick | TouchMovement::PadStick => None,
        }
    }
}

crate::util::named_cycle::named_cycle!(TouchMovement);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum TouchSneak {
    #[default]
    Toggle,
    Hold,
}

impl TouchSneak {
    pub const ALL: [TouchSneak; 2] = [TouchSneak::Toggle, TouchSneak::Hold];

    #[cfg(feature = "mobile_ui")]
    pub fn caption(self) -> &'static str {
        match self {
            TouchSneak::Toggle => crate::lang::tr!("options_screen.sneak.toggle"),
            TouchSneak::Hold => crate::lang::tr!("options_screen.sneak.hold"),
        }
    }

    pub fn serialized_name(self) -> &'static str {
        match self {
            TouchSneak::Toggle => "toggle",
            TouchSneak::Hold => "hold",
        }
    }
}

crate::util::named_cycle::named_cycle!(TouchSneak);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum TouchAim {
    #[default]
    Crosshair,
    Tap,
}

impl TouchAim {
    pub const ALL: [TouchAim; 2] = [TouchAim::Crosshair, TouchAim::Tap];

    #[cfg(feature = "mobile_ui")]
    pub fn caption(self) -> &'static str {
        match self {
            TouchAim::Crosshair => crate::lang::tr!("options_screen.aim.crosshair"),
            TouchAim::Tap => crate::lang::tr!("options_screen.aim.tap"),
        }
    }

    pub fn serialized_name(self) -> &'static str {
        match self {
            TouchAim::Crosshair => "crosshair",
            TouchAim::Tap => "tap",
        }
    }
}

crate::util::named_cycle::named_cycle!(TouchAim);

pub const LOD_CHUNKS_MAX: u32 = 32;
pub const LOD_CACHE_CHUNKS_MAX: u32 = 128;
pub const LOD_DETAIL_MIN: u32 = 4;
pub const LOD_DETAIL_MAX: u32 = 64;
const LOD_DETAIL_DEFAULT: u32 = 8;
pub const LOD_SEED_CHUNKS_MAX: u32 = 128;
const LOD_SEED_CHUNKS_DEFAULT: u32 = 8;

#[derive(Clone, Copy, Debug)]
pub struct GuiOptions {
    pub gui_scale: u32,
    pub fov: u32,
    pub fov_effects: u32,
    pub screen_effects: u32,
    pub damage_tilt: u32,
    pub hide_lightning_flashes: bool,
    pub clouds: crate::renderer::clouds::CloudStatus,
    pub particles: crate::renderer::particles::ParticleStatus,
    pub render_distance: u32,
    pub gamma: u32,
    pub antialiasing: bool,
    pub menu_blur: bool,
    pub post_effects: bool,
    pub animated_textures: bool,
    pub animated_items: bool,
    pub render_scale_step: u32,
    pub upscaling: Upscaling,
    pub smooth_lighting: bool,
    pub lighting_enabled: bool,
    pub cutout_leaves: bool,
    pub biome_blend: bool,
    pub chunk_fade: u32,
    pub max_fps: u32,
    pub vsync: bool,
    pub inactivity_fps_limit: InactivityFpsLimit,
    pub terrain_culling: TerrainCulling,
    pub auto_jump: bool,
    pub toggle_sprint: bool,
    pub double_tap_sprint: bool,
    pub mouse_sensitivity: f64,
    pub invert_mouse_x: bool,
    pub invert_mouse_y: bool,
    pub mouse_wheel_sensitivity: f64,
    pub discrete_mouse_scroll: bool,
    pub window_width: u32,
    pub window_height: u32,
    pub fullscreen: bool,
    pub main_hand_left: bool,
    #[cfg(feature = "skins")]
    pub skin_parts: u8,
    pub shader_quality: crate::renderer::terrain::ShaderQuality,
    pub shaders_enabled: bool,
    pub player_shadows: bool,
    pub entity_shadows: bool,
    pub improved_transparency: bool,
    pub touch_movement: TouchMovement,
    pub touch_sneak: TouchSneak,
    pub touch_aim: TouchAim,
    pub keyboard_suggestions: bool,
    pub detect_mouse: bool,
    pub mouse_hides_controls: bool,
    pub gyro: bool,
    pub gyro_sensitivity_x: u32,
    pub gyro_sensitivity_y: u32,
    pub gyro_invert_x: bool,
    pub gyro_invert_y: bool,
    pub gyro_dead_zone: u32,
    pub gyro_smoothing: u32,
    pub lod_enabled: bool,
    pub lod_chunks: u32,
    pub lod_cache_chunks: u32,
    pub lod_save: bool,
    pub lod_detail: u32,
    pub lod_seed_chunks: u32,
    pub allow_signed_chat: bool,
    pub always_show_op_items: bool,
    pub log_everything: bool,
    pub toast_advancement: bool,
    pub toast_recipe: bool,
    pub toast_system: bool,
    pub toast_time: u32,
    #[cfg(feature = "audio")]
    pub volumes: [u32; crate::audio::category::SoundCategory::COUNT],
    #[cfg(feature = "audio")]
    pub show_subtitles: bool,
    #[cfg(feature = "audio")]
    pub music_frequency: crate::audio::MusicFrequency,
    #[cfg(feature = "audio")]
    pub music_toast: now_playing::MusicToast,
    #[cfg(feature = "audio")]
    pub sound_device: Option<&'static str>,
    #[cfg(voice_chat)]
    pub voice_chat: bool,
}

#[cfg(feature = "audio")]
pub const VOLUME_DEFAULT: u32 = 100;

pub const TOAST_TIME_DEFAULT: u32 = 25;

pub const TOAST_TIME_MIN: i32 = 5;
pub const TOAST_TIME_MAX: i32 = 100;

pub const AUTO_JUMP_DEFAULT: bool = cfg!(feature = "mobile_ui");

pub const TOGGLE_SPRINT_DEFAULT: bool = cfg!(target_arch = "wasm32");

pub const MOUSE_SENSITIVITY_DEFAULT: f64 = 0.5;

pub fn log_mouse(value: i32) -> f64 {
    10f64.powf(f64::from(value) / 100.0)
}

pub const MOUSE_WHEEL_SLIDER_MIN: i32 = -200;
pub const MOUSE_WHEEL_SLIDER_MAX: i32 = 100;
pub const MOUSE_WHEEL_SENSITIVITY_MIN: f64 = 0.01;
pub const MOUSE_WHEEL_SENSITIVITY_MAX: f64 = 10.0;

pub const GYRO_SENSITIVITY_DEFAULT: u32 = 100;
pub const GYRO_SENSITIVITY_MAX: u32 = 500;
pub const GYRO_DEAD_ZONE_DEFAULT: u32 = 5;
pub const GYRO_DEAD_ZONE_MAX: u32 = 100;
pub const GYRO_SMOOTHING_MAX: u32 = 100;
pub const MOUSE_WHEEL_SENSITIVITY_DEFAULT: f64 = 1.0;

pub const WINDOW_SIZE_DEFAULT: (u32, u32) = (1280, 720);
#[cfg_attr(any(target_arch = "wasm32", target_os = "android"), allow(dead_code))]
pub const WINDOW_SIZE_MIN: (u32, u32) = (320, 240);

#[cfg_attr(any(target_arch = "wasm32", target_os = "android"), allow(dead_code))]
pub fn window_size(options: &GuiOptions) -> (u32, u32) {
    if options.window_width == 0 || options.window_height == 0 {
        return WINDOW_SIZE_DEFAULT;
    }
    (
        options.window_width.max(WINDOW_SIZE_MIN.0),
        options.window_height.max(WINDOW_SIZE_MIN.1),
    )
}

pub const MAX_FPS_MIN: u32 = 10;
pub const MAX_FPS_UNLIMITED: u32 = 260;
pub const MAX_FPS_DEFAULT: u32 = if cfg!(feature = "mobile_ui") || cfg!(target_arch = "wasm32") {
    60
} else {
    MAX_FPS_UNLIMITED
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InactivityFpsLimit {
    #[default]
    Minimized,
    Afk,
}

impl InactivityFpsLimit {
    fn name(self) -> &'static str {
        match self {
            InactivityFpsLimit::Minimized => "minimized",
            InactivityFpsLimit::Afk => "afk",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        [InactivityFpsLimit::Minimized, InactivityFpsLimit::Afk]
            .into_iter()
            .find(|limit| limit.name() == name)
    }
}

pub(crate) const UPSCALING_KEY: &str = "upscaling";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Upscaling {
    Pixelated,
    Smooth,
    Fsr,
}

impl Default for Upscaling {
    fn default() -> Self {
        if cfg!(feature = "mobile_ui") {
            Upscaling::Smooth
        } else {
            Upscaling::Pixelated
        }
    }
}

impl Upscaling {
    fn name(self) -> &'static str {
        match self {
            Upscaling::Pixelated => "pixelated",
            Upscaling::Smooth => "smooth",
            Upscaling::Fsr => "fsr",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        [Upscaling::Pixelated, Upscaling::Smooth, Upscaling::Fsr]
            .into_iter()
            .find(|upscaling| upscaling.name() == name)
    }

    #[cfg_attr(not(feature = "render_scale"), allow(dead_code))]
    pub fn next(self) -> Self {
        match self {
            Upscaling::Pixelated => Upscaling::Smooth,
            Upscaling::Smooth => Upscaling::Fsr,
            Upscaling::Fsr => Upscaling::Pixelated,
        }
    }
}

pub(crate) const TERRAIN_CULLING_KEY: &str = "terrainCulling";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TerrainCulling {
    #[default]
    Auto,
    Gpu,
    Cpu,
}

impl TerrainCulling {
    fn name(self) -> &'static str {
        match self {
            TerrainCulling::Auto => "auto",
            TerrainCulling::Gpu => "gpu",
            TerrainCulling::Cpu => "cpu",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        [
            TerrainCulling::Auto,
            TerrainCulling::Gpu,
            TerrainCulling::Cpu,
        ]
        .into_iter()
        .find(|culling| culling.name() == name)
    }

    pub fn next(self) -> Self {
        match self {
            TerrainCulling::Auto => TerrainCulling::Gpu,
            TerrainCulling::Gpu => TerrainCulling::Cpu,
            TerrainCulling::Cpu => TerrainCulling::Auto,
        }
    }
}

static STARTUP_TERRAIN_CULLING: std::sync::OnceLock<TerrainCulling> = std::sync::OnceLock::new();

pub(crate) fn saved_terrain_culling() -> TerrainCulling {
    *STARTUP_TERRAIN_CULLING.get_or_init(|| {
        load_options()
            .and_then(|json| {
                json.get(TERRAIN_CULLING_KEY)?
                    .as_str()
                    .and_then(TerrainCulling::from_name)
            })
            .unwrap_or_default()
    })
}

const LOG_EVERYTHING_KEY: &str = "logEverything";

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn saved_log_everything() -> bool {
    load_options()
        .and_then(|json| json.get(LOG_EVERYTHING_KEY)?.as_bool())
        .unwrap_or(false)
}

pub(crate) fn startup_terrain_culling() -> Option<TerrainCulling> {
    STARTUP_TERRAIN_CULLING.get().copied()
}

pub const VSYNC_DEFAULT: bool = !cfg!(target_os = "android");

pub const REDUCED_VIDEO_DEFAULTS: bool = cfg!(any(feature = "mobile_ui", target_arch = "wasm32"));

pub const MENU_BLUR_DEFAULT: bool = !REDUCED_VIDEO_DEFAULTS;

const ANIMATED_TEXTURES_KEY: &str = "animatedTextures";

const ANIMATED_ITEMS_KEY: &str = "animatedItemTextures";

pub const ANIMATED_TEXTURES_DEFAULT: bool = !REDUCED_VIDEO_DEFAULTS;

#[cfg(feature = "animated_textures")]
pub(crate) fn saved_animated_textures() -> bool {
    load_options()
        .and_then(|json| json.get(ANIMATED_TEXTURES_KEY)?.as_bool())
        .unwrap_or(ANIMATED_TEXTURES_DEFAULT)
}

pub const RENDER_DISTANCE_DEFAULT: u32 = if cfg!(feature = "mobile_ui") {
    MOBILE_RENDER_DISTANCE_BASE
} else if cfg!(target_arch = "wasm32") {
    4
} else {
    8
};

const MOBILE_RENDER_DISTANCE_BASE: u32 = 2;

#[cfg(any(test, all(feature = "mobile_ui", target_os = "android")))]
const RAM_STEPS_GIB: [f32; 4] = [3.5, 5.5, 7.0, 11.0];

#[cfg(any(test, all(feature = "mobile_ui", target_os = "android")))]
const CLOCK_STEPS_MHZ: [u32; 2] = [2350, 2900];

#[cfg(any(test, all(feature = "mobile_ui", target_os = "android")))]
const SLOW_CHIP_RAM_BONUS_MAX: u32 = 2;

#[cfg(any(test, all(feature = "mobile_ui", target_os = "android")))]
fn tiered_render_distance(ram_gib: f32, max_mhz: u32) -> u32 {
    let ram_bonus = RAM_STEPS_GIB
        .iter()
        .filter(|&&step| ram_gib >= step)
        .count() as u32;
    let clock_bonus = CLOCK_STEPS_MHZ
        .iter()
        .filter(|&&step| max_mhz >= step)
        .count() as u32;
    let ram_bonus = if clock_bonus == 0 {
        ram_bonus.min(SLOW_CHIP_RAM_BONUS_MAX)
    } else {
        ram_bonus
    };
    MOBILE_RENDER_DISTANCE_BASE + ram_bonus + clock_bonus
}

pub fn render_distance_default() -> u32 {
    #[cfg(all(feature = "mobile_ui", target_os = "android"))]
    {
        static TIERED: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
        *TIERED.get_or_init(|| match crate::platform::device::here() {
            Some(device) => {
                let distance = tiered_render_distance(device.ram_gib, device.max_mhz);
                crate::log_info!(
                    "options",
                    "default render distance {distance}: {:.1} GiB RAM, fastest core {} MHz",
                    device.ram_gib,
                    device.max_mhz
                );
                distance
            }
            None => {
                crate::log_info!(
                    "options",
                    "device probe failed; default render distance {RENDER_DISTANCE_DEFAULT}"
                );
                RENDER_DISTANCE_DEFAULT
            }
        })
    }
    #[cfg(not(all(feature = "mobile_ui", target_os = "android")))]
    {
        RENDER_DISTANCE_DEFAULT
    }
}

#[cfg(test)]
mod tiered_render_distance_tests {
    use super::tiered_render_distance;

    #[test]
    fn the_grid() {
        let clocks = [2200, 2400, 3200];
        for (ram, row) in [
            (1.8, [2, 3, 4]),
            (3.6, [3, 4, 5]),
            (5.6, [4, 5, 6]),
            (7.4, [4, 6, 7]),
            (11.2, [4, 7, 8]),
        ] {
            for (mhz, want) in clocks.into_iter().zip(row) {
                assert_eq!(
                    tiered_render_distance(ram, mhz),
                    want,
                    "{ram} GiB, {mhz} MHz"
                );
            }
        }
    }

    #[test]
    fn thresholds_are_inclusive() {
        assert_eq!(tiered_render_distance(3.5, 2350), 4);
        assert_eq!(tiered_render_distance(3.49, 2349), 2);
    }
}

pub const SMOOTH_LIGHTING_DEFAULT: bool = !REDUCED_VIDEO_DEFAULTS;

pub const LIGHTING_ENABLED_DEFAULT: bool = !cfg!(feature = "mobile_ui");

pub const CUTOUT_LEAVES_DEFAULT: bool = true;

pub const CHUNK_FADE_DEFAULT: u32 = 15;

pub const CHUNK_FADE_MAX: u32 = 40;

pub(crate) const CHUNK_FADE_KEY: &str = "chunkSectionFadeInTime";

pub(crate) const GAMMA_DEFAULT: u32 = 50;

pub const RENDER_SCALE_PERCENTS: [u32; 4] = [50, 66, 75, 100];

pub(crate) const RENDER_SCALE_STEP_DEFAULT: u32 = if cfg!(feature = "mobile_ui") {
    0
} else {
    RENDER_SCALE_PERCENTS.len() as u32 - 1
};

#[cfg_attr(
    not(all(feature = "mobile_ui", target_os = "android")),
    allow(dead_code)
)]
fn tiered_render_scale_step(distance: u32) -> u32 {
    let percent = match distance {
        0..=3 => 50,
        4 => 75,
        _ => 100,
    };
    RENDER_SCALE_PERCENTS
        .iter()
        .position(|&stop| stop == percent)
        .map_or(RENDER_SCALE_STEP_DEFAULT, |step| step as u32)
}

pub(crate) fn render_scale_step_default() -> u32 {
    #[cfg(all(feature = "mobile_ui", target_os = "android"))]
    {
        match crate::platform::device::here() {
            Some(device) => {
                tiered_render_scale_step(tiered_render_distance(device.ram_gib, device.max_mhz))
            }
            None => RENDER_SCALE_STEP_DEFAULT,
        }
    }
    #[cfg(not(all(feature = "mobile_ui", target_os = "android")))]
    {
        RENDER_SCALE_STEP_DEFAULT
    }
}

const RENDER_SCALE_KEY: &str = if cfg!(feature = "mobile_ui") {
    "renderScalePhysical"
} else {
    "renderScale"
};

pub fn render_scale_percent(step: u32) -> u32 {
    RENDER_SCALE_PERCENTS[(step as usize).min(RENDER_SCALE_PERCENTS.len() - 1)]
}

pub const GAMMA_MAX: u32 = 150;

pub const FOV_EFFECTS_DEFAULT: u32 = 100;

pub const SCREEN_EFFECTS_DEFAULT: u32 = 100;

pub const DAMAGE_TILT_DEFAULT: u32 = 100;

#[cfg(feature = "skins")]
pub const MODEL_PART_KEYS: [(&str, u8); 7] = [
    ("modelPart_cape", 0),
    ("modelPart_jacket", 1),
    ("modelPart_left_sleeve", 2),
    ("modelPart_right_sleeve", 3),
    ("modelPart_left_pants_leg", 4),
    ("modelPart_right_pants_leg", 5),
    ("modelPart_hat", 6),
];

impl Default for GuiOptions {
    fn default() -> Self {
        let mut chosen = load_options().map(chosen_from_stored).unwrap_or_default();
        let _legacy_fps = chosen.remove(LEGACY_FPS_KEY).and_then(|v| v.as_bool());
        #[cfg(feature = "hud_editor")]
        {
            *LEGACY_FPS.lock().unwrap_or_else(|e| e.into_inner()) = _legacy_fps;
        }
        let options = GuiOptions::from_stored(Some(&serde_json::Value::Object(chosen.clone())));
        *CHOSEN.lock().unwrap_or_else(|e| e.into_inner()) = chosen;
        options
    }
}

impl GuiOptions {
    pub fn defaults() -> Self {
        GuiOptions::from_stored(None)
    }

    pub fn real_chunks(&self) -> u32 {
        let kept = if cfg!(feature = "render_lod") && self.lod_enabled {
            self.lod_chunks
        } else {
            0
        };
        self.render_distance + kept
    }

    pub fn view_chunks(&self) -> u32 {
        #[cfg(feature = "render_lod")]
        return self.real_chunks() + crate::renderer::lod::chunks();
        #[cfg(not(feature = "render_lod"))]
        self.real_chunks()
    }

    #[cfg(feature = "render_lod")]
    pub fn lod_bands(&self) -> [u32; 3] {
        [1, 3, 7].map(|n| self.real_chunks() + self.lod_detail * n)
    }

    #[cfg(feature = "render_lod")]
    pub fn lod_cache_radius(&self) -> u32 {
        if self.lod_enabled && self.lod_cache_chunks > 0 {
            self.real_chunks() + self.lod_cache_chunks
        } else {
            0
        }
    }

    #[cfg(feature = "render_lod")]
    pub fn cache_radius(&self) -> u32 {
        if self.lod_enabled && self.lod_chunks > 0 {
            self.real_chunks()
        } else {
            0
        }
    }

    fn from_stored(stored: Option<&serde_json::Value>) -> Self {
        let value = |key: &str| stored.and_then(|json| json.get(key).cloned());
        let flag =
            |key: &str, default: bool| value(key).and_then(|v| v.as_bool()).unwrap_or(default);
        let effect_scale = |key: &str, default: u32| {
            value(key)
                .and_then(|v| v.as_u64())
                .map_or(default, |v| v as u32)
                .min(default)
        };
        GuiOptions {
            gui_scale: value("guiScale")
                .and_then(|v| v.as_u64())
                .map(|v| v as u32)
                .unwrap_or(0),
            fov: value("fov")
                .and_then(|v| v.as_u64())
                .map(|v| v as u32)
                .unwrap_or(crate::renderer::systems::VANILLA_FOV_DEGREES as u32),
            fov_effects: effect_scale("fovEffectScale", FOV_EFFECTS_DEFAULT),
            screen_effects: effect_scale("screenEffectScale", SCREEN_EFFECTS_DEFAULT),
            damage_tilt: effect_scale("damageTiltStrength", DAMAGE_TILT_DEFAULT),
            hide_lightning_flashes: flag("hideLightningFlashes", false),
            clouds: value("renderClouds")
                .and_then(|v| v.as_str().and_then(CloudStatus::from_serialized_name))
                .unwrap_or(if REDUCED_VIDEO_DEFAULTS {
                    CloudStatus::Fast
                } else {
                    CloudStatus::default()
                }),
            particles: value("particles")
                .and_then(|v| {
                    v.as_str()
                        .and_then(crate::renderer::particles::ParticleStatus::from_serialized_name)
                })
                .unwrap_or(if REDUCED_VIDEO_DEFAULTS {
                    crate::renderer::particles::ParticleStatus::Decreased
                } else {
                    crate::renderer::particles::ParticleStatus::All
                }),
            render_distance: value("renderDistance")
                .and_then(|v| v.as_u64())
                .map(|v| v as u32)
                .unwrap_or_else(render_distance_default),
            gamma: value("gamma")
                .and_then(|v| v.as_u64())
                .map(|v| v as u32)
                .unwrap_or(GAMMA_DEFAULT)
                .min(GAMMA_MAX),
            antialiasing: flag("antialiasing", false),
            menu_blur: value("menuBlur")
                .and_then(|v| v.as_bool())
                .unwrap_or(MENU_BLUR_DEFAULT),
            post_effects: flag("postEffects", true),
            animated_textures: flag(ANIMATED_TEXTURES_KEY, ANIMATED_TEXTURES_DEFAULT),
            animated_items: flag(ANIMATED_ITEMS_KEY, false),
            render_scale_step: value(RENDER_SCALE_KEY)
                .and_then(|v| v.as_u64())
                .and_then(|percent| {
                    RENDER_SCALE_PERCENTS
                        .iter()
                        .position(|&stop| u64::from(stop) == percent)
                })
                .map(|step| step as u32)
                .unwrap_or_else(render_scale_step_default),
            upscaling: value(UPSCALING_KEY)
                .and_then(|v| v.as_str().and_then(Upscaling::from_name))
                .unwrap_or_default(),
            smooth_lighting: flag("ao", SMOOTH_LIGHTING_DEFAULT),
            lighting_enabled: flag("lightingEnabled", LIGHTING_ENABLED_DEFAULT),
            cutout_leaves: flag("cutoutLeaves", CUTOUT_LEAVES_DEFAULT),
            biome_blend: flag("biomeBlend", false),
            chunk_fade: value(CHUNK_FADE_KEY)
                .and_then(|v| v.as_f64())
                .filter(|seconds| (0.0..=2.0).contains(seconds))
                .map_or(CHUNK_FADE_DEFAULT, |seconds| {
                    (seconds * 20.0).round() as u32
                })
                .min(CHUNK_FADE_MAX),
            max_fps: value("maxFps")
                .and_then(|v| v.as_u64())
                .map(|v| v as u32)
                .unwrap_or(MAX_FPS_DEFAULT)
                .clamp(MAX_FPS_MIN, MAX_FPS_UNLIMITED),
            vsync: flag("vsync", VSYNC_DEFAULT),
            inactivity_fps_limit: value("inactivityFpsLimit")
                .and_then(|v| v.as_str().and_then(InactivityFpsLimit::from_name))
                .unwrap_or_default(),
            terrain_culling: value(TERRAIN_CULLING_KEY)
                .and_then(|v| v.as_str().and_then(TerrainCulling::from_name))
                .unwrap_or_default(),
            auto_jump: flag("autoJump", AUTO_JUMP_DEFAULT),
            toggle_sprint: flag("toggleSprint", TOGGLE_SPRINT_DEFAULT),
            double_tap_sprint: flag("doubleTapSprint", false),
            mouse_sensitivity: value("mouseSensitivity")
                .and_then(|v| v.as_f64())
                .filter(|v| v.is_finite())
                .unwrap_or(MOUSE_SENSITIVITY_DEFAULT)
                .clamp(0.0, 1.0),
            invert_mouse_x: flag("invertXMouse", false),
            invert_mouse_y: flag("invertYMouse", false),
            mouse_wheel_sensitivity: value("mouseWheelSensitivity")
                .and_then(|v| v.as_f64())
                .filter(|v| v.is_finite())
                .unwrap_or(MOUSE_WHEEL_SENSITIVITY_DEFAULT)
                .clamp(MOUSE_WHEEL_SENSITIVITY_MIN, MOUSE_WHEEL_SENSITIVITY_MAX),
            discrete_mouse_scroll: flag("discrete_mouse_scroll", false),
            window_width: value("windowWidth")
                .and_then(|v| v.as_u64())
                .map_or(0, |v| v.min(u64::from(u32::MAX)) as u32),
            window_height: value("windowHeight")
                .and_then(|v| v.as_u64())
                .map_or(0, |v| v.min(u64::from(u32::MAX)) as u32),
            fullscreen: flag("fullscreen", false),
            main_hand_left: value("mainHand").and_then(|v| v.as_str().map(|s| s == "left"))
                == Some(true),
            #[cfg(feature = "skins")]
            skin_parts: {
                let mut parts = 0u8;
                for (key, bit) in MODEL_PART_KEYS {
                    if flag(key, true) {
                        parts |= 1 << bit;
                    }
                }
                parts
            },
            shader_quality: value("shaderQuality")
                .and_then(|v| {
                    v.as_str()
                        .and_then(crate::renderer::terrain::ShaderQuality::from_serialized_name)
                })
                .unwrap_or_default(),
            shaders_enabled: flag("shaders", false),
            player_shadows: flag("playerShadows", false),
            entity_shadows: flag("entityShadows", false),
            improved_transparency: flag("improvedTransparency", false),
            touch_movement: value("touchMovement")
                .and_then(|v| v.as_str().and_then(TouchMovement::from_saved))
                .unwrap_or_default(),
            touch_sneak: value("touchSneak")
                .and_then(|v| v.as_str().and_then(TouchSneak::from_serialized_name))
                .unwrap_or_default(),
            touch_aim: value("touchAim")
                .and_then(|v| v.as_str().and_then(TouchAim::from_serialized_name))
                .unwrap_or_default(),
            keyboard_suggestions: flag("keyboardSuggestions", true),
            detect_mouse: flag("detectMouse", true),
            mouse_hides_controls: flag("mouseHidesControls", true),
            gyro: flag("gyroscope", false),
            gyro_sensitivity_x: value("gyroSensitivityX")
                .and_then(|v| v.as_u64())
                .map_or(GYRO_SENSITIVITY_DEFAULT, |v| {
                    v.min(GYRO_SENSITIVITY_MAX.into()) as u32
                }),
            gyro_sensitivity_y: value("gyroSensitivityY")
                .and_then(|v| v.as_u64())
                .map_or(GYRO_SENSITIVITY_DEFAULT, |v| {
                    v.min(GYRO_SENSITIVITY_MAX.into()) as u32
                }),
            gyro_invert_x: flag("gyroInvertX", false),
            gyro_invert_y: flag("gyroInvertY", false),
            gyro_dead_zone: value("gyroDeadZone")
                .and_then(|v| v.as_u64())
                .map_or(GYRO_DEAD_ZONE_DEFAULT, |v| {
                    v.min(GYRO_DEAD_ZONE_MAX.into()) as u32
                }),
            gyro_smoothing: value("gyroSmoothing")
                .and_then(|v| v.as_u64())
                .map_or(0, |v| v.min(GYRO_SMOOTHING_MAX.into()) as u32),
            lod_enabled: flag("lodEnabled", false),
            lod_chunks: value("lodChunks")
                .and_then(|v| v.as_u64())
                .map_or(0, |v| v.min(LOD_CHUNKS_MAX.into()) as u32),
            lod_cache_chunks: value("lodCacheChunks")
                .and_then(|v| v.as_u64())
                .map_or(0, |v| v.min(LOD_CACHE_CHUNKS_MAX.into()) as u32),
            lod_save: flag("lodSave", false),
            lod_detail: value("lodDetail")
                .and_then(|v| v.as_u64())
                .map_or(LOD_DETAIL_DEFAULT, |v| {
                    v.clamp(LOD_DETAIL_MIN.into(), LOD_DETAIL_MAX.into()) as u32
                }),
            lod_seed_chunks: value("lodSeedChunks")
                .and_then(|v| v.as_u64())
                .map_or(LOD_SEED_CHUNKS_DEFAULT, |v| {
                    v.min(LOD_SEED_CHUNKS_MAX.into()) as u32
                }),
            allow_signed_chat: flag("allowSignedChat", false),
            log_everything: flag(LOG_EVERYTHING_KEY, false),
            always_show_op_items: flag("alwaysShowOpItems", false),
            toast_advancement: flag("toastAdvancement", true),
            toast_recipe: flag("toastRecipe", true),
            toast_system: flag("toastSystem", true),
            toast_time: value("toastDisplayTime")
                .and_then(|v| v.as_f64())
                .map(|v| (v * 10.0).round() as u32)
                .unwrap_or(TOAST_TIME_DEFAULT)
                .clamp(TOAST_TIME_MIN as u32, TOAST_TIME_MAX as u32),
            #[cfg(feature = "audio")]
            volumes: {
                let mut volumes = [VOLUME_DEFAULT; crate::audio::category::SoundCategory::COUNT];
                for category in crate::audio::category::SoundCategory::ALL {
                    volumes[category.index()] = value(&format!("soundCategory_{}", category.key()))
                        .and_then(|v| v.as_u64())
                        .map(|v| v as u32)
                        .unwrap_or(VOLUME_DEFAULT)
                        .min(100);
                }
                volumes
            },
            #[cfg(feature = "audio")]
            show_subtitles: flag("showSubtitles", false),
            #[cfg(feature = "audio")]
            music_frequency: value("musicFrequency")
                .and_then(|v| {
                    v.as_str()
                        .and_then(crate::audio::MusicFrequency::from_serialized_name)
                })
                .unwrap_or_default(),
            #[cfg(feature = "audio")]
            music_toast: value("musicToast")
                .and_then(|v| v.as_str().and_then(now_playing::MusicToast::from_name))
                .unwrap_or_default(),
            #[cfg(feature = "audio")]
            sound_device: value("soundDevice").and_then(|v| {
                v.as_str()
                    .filter(|name| !name.is_empty())
                    .map(|name| crate::util::intern(name.to_owned()))
            }),
            #[cfg(voice_chat)]
            voice_chat: flag("voiceChat", false),
        }
    }
}

const LEGACY_FPS_KEY: &str = "fpsCounter";
#[cfg(feature = "hud_editor")]
static LEGACY_FPS: std::sync::Mutex<Option<bool>> = std::sync::Mutex::new(None);

#[cfg(feature = "hud_editor")]
pub(in crate::gui) fn migrate_fps_counter(apply: impl FnOnce(bool)) {
    let Some(on) = LEGACY_FPS.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return;
    };
    apply(on);
    let mut file = CHOSEN.lock().unwrap_or_else(|e| e.into_inner()).clone();
    file.insert(OPTIONS_FORMAT_KEY.to_owned(), OPTIONS_FORMAT.into());
    crate::platform::storage::OPTIONS.store(&serde_json::Value::Object(file).to_string());
}

fn load_options() -> Option<serde_json::Value> {
    let text = crate::platform::storage::OPTIONS.load()?;
    serde_json::from_str(&text).ok()
}

const OPTIONS_FORMAT_KEY: &str = "optionsFormat";
const OPTIONS_FORMAT: u64 = 2;

fn format_1_default(key: &str) -> Option<serde_json::Value> {
    let web = cfg!(all(target_arch = "wasm32", not(feature = "mobile_ui")));
    match key {
        "toggleSprint" | LEGACY_FPS_KEY => Some(true.into()),
        "renderDistance" if web => Some(8u32.into()),
        "ao" if web => Some(true.into()),
        "renderClouds" if web => Some(CloudStatus::Fancy.serialized_name().into()),
        "particles" if web => Some(
            crate::renderer::particles::ParticleStatus::All
                .serialized_name()
                .into(),
        ),
        _ => None,
    }
}

static CHOSEN: std::sync::LazyLock<std::sync::Mutex<serde_json::Map<String, serde_json::Value>>> =
    std::sync::LazyLock::new(Default::default);

fn chosen_from_stored(stored: serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
    let serde_json::Value::Object(mut map) = stored else {
        return serde_json::Map::new();
    };
    let format = map
        .remove(OPTIONS_FORMAT_KEY)
        .and_then(|v| v.as_u64())
        .unwrap_or(1);
    if format >= OPTIONS_FORMAT {
        return map;
    }
    let defaults = options_json(&GuiOptions::defaults());
    map.retain(|key, value| {
        let old_default = format_1_default(key).or_else(|| defaults.get(key.as_str()).cloned());
        old_default.as_ref() != Some(value)
    });
    map
}

pub fn reset_options(options: &mut GuiOptions, is_key: impl Fn(&str) -> bool) {
    let defaults = options_json(&GuiOptions::defaults());
    let mut json = options_json(options);
    if let (Some(map), Some(defaults)) = (json.as_object_mut(), defaults.as_object()) {
        for (key, value) in map.iter_mut() {
            if is_key(key) {
                if let Some(default) = defaults.get(key) {
                    *value = default.clone();
                }
            }
        }
    }
    *options = GuiOptions::from_stored(Some(&json));
    CHOSEN
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|key, _| !is_key(key));
}

pub fn save_options(options: &GuiOptions) {
    #[cfg(not(target_arch = "wasm32"))]
    crate::diag::session_log::set_everything(options.log_everything);
    let current = options_json(options);
    let defaults = options_json(&GuiOptions::defaults());
    let mut chosen = CHOSEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(current) = current.as_object() {
        for (key, value) in current {
            if chosen.contains_key(key) || defaults.get(key) != Some(value) {
                chosen.insert(key.clone(), value.clone());
            }
        }
    }
    let mut file = chosen.clone();
    file.insert(OPTIONS_FORMAT_KEY.to_owned(), OPTIONS_FORMAT.into());
    let text = serde_json::Value::Object(file).to_string();
    if widgets::slider_dragging() {
        *PENDING_OPTIONS.lock().unwrap_or_else(|e| e.into_inner()) = Some(text);
        return;
    }
    PENDING_OPTIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    crate::platform::storage::OPTIONS.store(&text);
}

#[cfg(any(feature = "eagler", target_arch = "wasm32"))]
const CUSTOM_PROXY_NAME_KEY: &str = "customProxyName";
#[cfg(any(feature = "eagler", target_arch = "wasm32"))]
const CUSTOM_PROXY_URL_KEY: &str = "customProxyUrl";

#[cfg(any(feature = "eagler", target_arch = "wasm32"))]
pub(crate) fn custom_proxy() -> Option<(String, String)> {
    let chosen = CHOSEN.lock().unwrap_or_else(|e| e.into_inner());
    let get = |key: &str| chosen.get(key).and_then(|v| v.as_str()).map(str::to_owned);
    Some((get(CUSTOM_PROXY_NAME_KEY)?, get(CUSTOM_PROXY_URL_KEY)?))
}

#[cfg(any(feature = "eagler", target_arch = "wasm32"))]
pub(crate) fn set_custom_proxy(name: &str, url: &str) {
    let mut chosen = CHOSEN.lock().unwrap_or_else(|e| e.into_inner());
    chosen.insert(CUSTOM_PROXY_NAME_KEY.to_owned(), name.into());
    chosen.insert(CUSTOM_PROXY_URL_KEY.to_owned(), url.into());
    let mut file = chosen.clone();
    file.insert(OPTIONS_FORMAT_KEY.to_owned(), OPTIONS_FORMAT.into());
    crate::platform::storage::OPTIONS.store(&serde_json::Value::Object(file).to_string());
}

static PENDING_OPTIONS: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub(in crate::gui) fn flush_pending_options() {
    let pending = PENDING_OPTIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    if let Some(text) = pending {
        crate::platform::storage::OPTIONS.store(&text);
    }
}

fn options_json(options: &GuiOptions) -> serde_json::Value {
    let mut json = serde_json::json!({
        "guiScale": options.gui_scale,
        "fov": options.fov,
        "fovEffectScale": options.fov_effects,
        "screenEffectScale": options.screen_effects,
        "damageTiltStrength": options.damage_tilt,
        "hideLightningFlashes": options.hide_lightning_flashes,
        "renderClouds": options.clouds.serialized_name(),
        "particles": options.particles.serialized_name(),
        "renderDistance": options.render_distance,
        "gamma": options.gamma,
        "antialiasing": options.antialiasing,
        "menuBlur": options.menu_blur,
        "postEffects": options.post_effects,
        (ANIMATED_TEXTURES_KEY): options.animated_textures,
        (ANIMATED_ITEMS_KEY): options.animated_items,
        (RENDER_SCALE_KEY): render_scale_percent(options.render_scale_step),
        "ao": options.smooth_lighting,
        "lightingEnabled": options.lighting_enabled,
        "cutoutLeaves": options.cutout_leaves,
        "biomeBlend": options.biome_blend,
        (CHUNK_FADE_KEY): f64::from(options.chunk_fade) / 20.0,
        "maxFps": options.max_fps,
        "vsync": options.vsync,
        "inactivityFpsLimit": options.inactivity_fps_limit.name(),
        (TERRAIN_CULLING_KEY): options.terrain_culling.name(),
        "autoJump": options.auto_jump,
        "toggleSprint": options.toggle_sprint,
        "doubleTapSprint": options.double_tap_sprint,
        "mainHand": if options.main_hand_left { "left" } else { "right" },
        "shaders": options.shaders_enabled,
        "shaderQuality": options.shader_quality.serialized_name(),
        "playerShadows": options.player_shadows,
        "entityShadows": options.entity_shadows,
        "improvedTransparency": options.improved_transparency,
        "touchMovement": options.touch_movement.serialized_name(),
        "touchSneak": options.touch_sneak.serialized_name(),
        "lodEnabled": options.lod_enabled,
        "lodChunks": options.lod_chunks,
        "lodCacheChunks": options.lod_cache_chunks,
        "lodSave": options.lod_save,
        "lodDetail": options.lod_detail,
        "lodSeedChunks": options.lod_seed_chunks,
        "allowSignedChat": options.allow_signed_chat,
        "alwaysShowOpItems": options.always_show_op_items,
        (LOG_EVERYTHING_KEY): options.log_everything,
        "toastAdvancement": options.toast_advancement,
        "toastRecipe": options.toast_recipe,
        "toastSystem": options.toast_system,
        "toastDisplayTime": options.toast_time as f64 / 10.0,
    });
    {
        let map = json.as_object_mut().expect("json! object literal");
        let mut put = |key: &str, value: serde_json::Value| {
            map.insert(key.to_owned(), value);
        };
        put(UPSCALING_KEY, options.upscaling.name().into());
        put("mouseSensitivity", options.mouse_sensitivity.into());
        put("invertXMouse", options.invert_mouse_x.into());
        put("invertYMouse", options.invert_mouse_y.into());
        put(
            "mouseWheelSensitivity",
            options.mouse_wheel_sensitivity.into(),
        );
        put(
            "discrete_mouse_scroll",
            options.discrete_mouse_scroll.into(),
        );
        put("windowWidth", options.window_width.into());
        put("windowHeight", options.window_height.into());
        put("fullscreen", options.fullscreen.into());
        put("touchAim", options.touch_aim.serialized_name().into());
        put("keyboardSuggestions", options.keyboard_suggestions.into());
        put("detectMouse", options.detect_mouse.into());
        put("mouseHidesControls", options.mouse_hides_controls.into());
        put("gyroscope", options.gyro.into());
        put("gyroSensitivityX", options.gyro_sensitivity_x.into());
        put("gyroSensitivityY", options.gyro_sensitivity_y.into());
        put("gyroInvertX", options.gyro_invert_x.into());
        put("gyroInvertY", options.gyro_invert_y.into());
        put("gyroDeadZone", options.gyro_dead_zone.into());
        put("gyroSmoothing", options.gyro_smoothing.into());
    }
    #[cfg(feature = "skins")]
    {
        let map = json.as_object_mut().expect("json! object literal");
        for (key, bit) in MODEL_PART_KEYS {
            map.insert(
                key.to_string(),
                serde_json::json!(options.skin_parts & (1 << bit) != 0),
            );
        }
    }
    #[cfg(feature = "audio")]
    {
        let map = json.as_object_mut().expect("json! object literal");
        for category in crate::audio::category::SoundCategory::ALL {
            map.insert(
                format!("soundCategory_{}", category.key()),
                serde_json::json!(options.volumes[category.index()]),
            );
        }
        map.insert(
            "showSubtitles".to_owned(),
            serde_json::json!(options.show_subtitles),
        );
        map.insert(
            "musicFrequency".to_owned(),
            serde_json::json!(options.music_frequency.serialized_name()),
        );
        map.insert(
            "musicToast".to_owned(),
            serde_json::json!(options.music_toast.serialized_name()),
        );
        map.insert(
            "soundDevice".to_owned(),
            serde_json::json!(options.sound_device.unwrap_or("")),
        );
        #[cfg(voice_chat)]
        map.insert("voiceChat".to_owned(), options.voice_chat.into());
    }
    json
}

#[derive(Resource, Default)]
pub struct GuiState {
    pub screen: Screen,
    pub creative: creative::CreativeState,
    pub puppet: puppet::Worn,
    pub chat: chat::ChatState,
    pub sign_edit: sign_edit::SignEditState,
    pub command_block: command_block::CommandBlockState,
    pub op_blocks: op_blocks::OpBlocksState,
    pub book: book::BookState,
    pub dialog: dialog::DialogState,
    pub advanced_tooltips: bool,
    pub tab_list_held: bool,
    pub tablist: tablist::TabListState,
    pub hearts: health::HeartAnim,
    pub screen_effects: screen_effects::ScreenEffects,
    pub chunk_borders: bool,
    pub hide_gui: bool,
    pub slots: slots::SlotState,
    pub container: container::ContainerUi,
    pub recipe_book: recipe_book::RecipeBookUi,
    #[cfg(feature = "ui_utils")]
    pub ui_utils: crate::modules::ui_utils::Overlay,
    pub inventory_tweaks: crate::modules::inventory_tweaks::Overlay,
    pub ghost: recipe_book_ghost::GhostSlots,
    pub book_requests: Vec<crate::client::recipes::BookRequest>,
    pub book_clock: Option<f32>,
    #[cfg(feature = "click_gui")]
    pub clickgui: clickgui::ClickGuiState,
    #[cfg(feature = "click_gui")]
    pub clickgui_parent: Screen,
    #[cfg(lua_mods)]
    pub lua_list: lua_list::LuaListState,
    pub hud_state: hud_layout::HudState,
    #[cfg(feature = "tutorial")]
    pub tutorial: tutorial::Tutorial,
    pub options: GuiOptions,
    pub keybinds: keybinds::KeyBinds,
    pub controls_scroll: f32,
    pub controls_scroll_drag: Option<f32>,
    pub mouse_scroll: f32,
    pub mouse_scroll_drag: Option<f32>,
    #[cfg(feature = "gamepad")]
    pub gamepad_scroll: f32,
    #[cfg(feature = "gamepad")]
    pub gamepad_scroll_drag: Option<f32>,
    #[cfg(all(feature = "mobile_ui", target_os = "android"))]
    pub gyro_scroll: f32,
    #[cfg(all(feature = "mobile_ui", target_os = "android"))]
    pub gyro_scroll_drag: Option<f32>,
    pub nav: Option<Screen>,
    pub screen_buttons: Vec<MouseButton>,
    pub death: death::DeathState,
    pub win: winscreen::WinState,
    pub config_phase: configphase::State,
    pub level_loading: level_loading::State,
    pub advancements: advancements::AdvancementsUi,
    pub stats: stats::StatsUi,
    pub world_options: world_options::State,
    pub credits_parent: Screen,
    pub gamemode_switcher: gamemode_switcher::SwitcherState,
    pub quit: bool,
    pub disconnect: bool,
    pub menu: multiplayer::MenuState,
    pub profile: profile::ProfileState,
    pub video_scroll: f32,
    pub video_scroll_drag: Option<f32>,
    pub game_scroll: f32,
    pub game_scroll_drag: Option<f32>,
    pub confirm_reset_all: bool,
    #[cfg(feature = "asset_download")]
    pub confirm_clear_assets: bool,
    #[cfg(feature = "asset_download")]
    pub storage_nothing_missing: bool,
    #[cfg(all(feature = "update_checker", not(target_arch = "wasm32")))]
    pub storage_update_checker_reset: bool,
    #[cfg(feature = "benchmark_feature")]
    pub benchmark: benchmark::Benchmark,
    #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
    pub asset_transfer: assetexport::State,
    #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
    pub asset_import: assetimport::State,
    pub log_export: logexport::State,
    #[cfg(feature = "replay")]
    pub replays: replays::State,
    pub networking: networking::State,
    #[cfg(feature = "asset_download")]
    pub language: language::State,
    #[cfg(singleplayer)]
    pub worlds: worlds::State,
    #[cfg(feature = "shader_support")]
    pub shaderpacks: shaderpacks::State,
    #[cfg(seed_lod)]
    pub lod_seed: options::LodSeed,
    #[cfg(resource_packs)]
    pub resourcepacks: resourcepacks::State,
    #[cfg(explore_modrinth)]
    pub explore_packs: explore_packs::State,
    pub options_parent: Screen,
    pub server_pack_parent: Screen,
    pub disconnect_reason: Option<Vec<crate::text::Span>>,
    pub connect: Option<String>,
    #[cfg(feature = "lan_discovery")]
    pub connect_lan: bool,
    pub hud: hud::HudInfo,
    pub hud_overlays: hud::HudOverlays,
    pub toasts: toast::Toasts,
    pub spectator_menu: spectator_menu::SpectatorMenuState,
    #[cfg(feature = "audio")]
    pub subtitles: subtitles::Subtitles,
    #[cfg(feature = "mobile_ui")]
    pub mobile: crate::mobile::MobileUi,
}

impl GuiState {
    pub fn menu_blur_wanted(&self) -> bool {
        let asks = false;
        self.options.menu_blur && asks
    }

    pub fn claim_buttons(&mut self, buttons: &ButtonInput<MouseButton>) {
        for b in buttons.get_pressed() {
            if !self.screen_buttons.contains(b) {
                self.screen_buttons.push(*b);
            }
        }
    }

    pub fn anvil_typing(&self) -> bool {
        self.screen == Screen::Container(ContainerKind::Anvil) && self.container.anvil.editable()
    }

    pub fn slot_screen_typing(&self) -> bool {
        #[cfg(feature = "ui_utils")]
        if self.ui_utils.holds_keyboard() {
            return true;
        }
        self.anvil_typing()
            || (self.screen == Screen::Creative && self.creative.search_focused())
            || self.recipe_book.search_focused()
    }

    pub fn screen_is_menu(&self) -> bool {
        if self.screen == Screen::Credits {
            return self.credits_parent.is_menu();
        }
        self.screen.is_menu()
    }

    pub fn benchmark_running(&self) -> bool {
        #[cfg(feature = "benchmark_feature")]
        {
            self.screen == Screen::Benchmark && self.benchmark.running()
        }
        #[cfg(not(feature = "benchmark_feature"))]
        {
            false
        }
    }

    pub fn in_menu(&self) -> bool {
        if self.screen_is_menu() || (self.screen.is_options() && self.options_parent.is_menu()) {
            return true;
        }
        if self.screen == Screen::Dialog && self.dialog.parent().is_menu() {
            return true;
        }
        #[cfg(feature = "hud_editor")]
        if self.screen == Screen::HudEditor && self.hud_state.over_menu {
            return true;
        }
        #[cfg(feature = "click_gui")]
        {
            self.screen == Screen::ClickGui && self.clickgui_over_menu()
        }
        #[cfg(not(feature = "click_gui"))]
        {
            false
        }
    }

    #[cfg(feature = "click_gui")]
    pub fn clickgui_over_menu(&self) -> bool {
        self.clickgui_parent.is_menu()
            || (self.clickgui_parent.is_options() && self.options_parent.is_menu())
    }
}

#[derive(Default)]
pub struct Snapshot {
    pub action_bar: Option<(Vec<crate::text::Span>, bool)>,
    pub title_text: Option<Vec<crate::text::Span>>,
    pub subtitle_text: Option<Vec<crate::text::Span>>,
    pub title_times: Option<(Option<u32>, Option<u32>, Option<u32>)>,
    pub titles_clear: Option<bool>,
    pub world_stopped: bool,
    pub menu_slots: std::sync::Arc<[SlotStack]>,
    pub attack_strength: f32,
    pub attack_delay: f32,
    pub targeted_entity: bool,
    pub hotbar: std::sync::Arc<[SlotStack]>,
    pub hotbar_pop: [f32; 10],
    pub armor: std::sync::Arc<[SlotStack]>,
    pub extra_hud: crate::modules::extra_hud::widgets::Readout,
    pub carried: SlotStack,
    pub creative_cursor: Option<crate::session::CreativeAnswer>,
    pub saved_hotbars: Option<std::sync::Arc<crate::play::saved_hotbars::Published>>,
    pub selected: u8,
    pub gamemode: Gamemode,
    pub op_level: u8,
    pub health: f32,
    pub food: u32,
    pub saturation: f32,
    pub health_display: crate::session::HealthDisplay,
    pub hardcore: bool,
    pub health_epoch: u32,
    pub jump_charge: Option<f32>,
    pub jump_cooldown: bool,
    pub air_supply: i32,
    pub eye_in_water: bool,
    pub chat_incoming: Vec<crate::session::ChatEntry>,
    pub toast_incoming: Vec<toast::ToastEvent>,
    pub chat_error: Option<String>,
    pub container_title: std::sync::Arc<[crate::text::Span]>,
    pub container_id: i32,
    pub container_data: crate::session::ContainerData,
    pub enchant_clues: [Option<Box<str>>; 3],
    pub merchant: Option<std::sync::Arc<crate::session::MerchantOffers>>,
    pub merchant_future_xp: u32,
    pub stonecutter_recipes: std::sync::Arc<[crate::session::StonecutterRecipe]>,
    pub advancements: Option<std::sync::Arc<crate::client::advancements::AdvancementTree>>,
    pub advancement_tab: Option<u32>,
    pub tick_rate: crate::session::TickRate,
    pub active_effects: Vec<crate::play::mob_effects::MobEffectInstance>,
    pub xp_progress: f32,
    pub xp_level: u32,
    pub xp_recent_gain: bool,
    pub waypoints: std::sync::Arc<Vec<crate::session::WaypointInfo>>,
    pub eye_pos: [f64; 3],
    pub feet_pos: [f64; 3],
    pub camera_yaw: f32,
    pub camera_pitch: f32,
    pub sleep_timer: u32,
    pub tab_list: std::sync::Arc<crate::client::tablist::TabList>,
    pub sidebar: std::sync::Arc<crate::client::tablist::Sidebar>,
    pub boss_bars: std::sync::Arc<Vec<crate::client::bossbar::BossBar>>,
    #[allow(
        dead_code,
        reason = "published session state the sleep screen does not read yet"
    )]
    pub sleeping: bool,
    pub recipe_book: Option<std::sync::Arc<crate::client::recipes::RecipeBook>>,
    pub recipe_ghost: Option<crate::client::recipes::ResolvedDisplay>,
}

impl Snapshot {
    pub fn is_creative(&self) -> bool {
        self.gamemode == Gamemode::Creative
    }

    pub fn hotbar(&self, i: usize) -> &SlotStack {
        static EMPTY: std::sync::LazyLock<SlotStack> = std::sync::LazyLock::new(SlotStack::default);
        self.hotbar.get(i).unwrap_or(&EMPTY)
    }

    pub fn offhand(&self) -> &SlotStack {
        static EMPTY: std::sync::LazyLock<SlotStack> = std::sync::LazyLock::new(SlotStack::default);
        self.hotbar.get(9).unwrap_or(&EMPTY)
    }

    pub fn slot(&self, i: usize) -> &SlotStack {
        static EMPTY: std::sync::LazyLock<SlotStack> = std::sync::LazyLock::new(SlotStack::default);
        self.menu_slots.get(i).unwrap_or(&EMPTY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(item: &'static str) -> SlotStack {
        SlotStack {
            item,
            count: 1,
            ..Default::default()
        }
    }

    #[test]
    fn hotbar_and_offhand_ignore_menu_slots_shape() {
        let mut menu_slots = vec![SlotStack::default(); 46];
        menu_slots[45] = stack("stone");
        let mut hotbar = vec![SlotStack::default(); 10];
        hotbar[3] = stack("diamond_pickaxe");
        hotbar[9] = stack("shield");

        let snap = Snapshot {
            menu_slots: menu_slots.into(),
            hotbar: hotbar.into(),
            ..Default::default()
        };

        assert_eq!(snap.hotbar(3).item, "diamond_pickaxe");
        assert_eq!(snap.offhand().item, "shield");
        assert!(snap.hotbar(0).is_empty());
    }
}

pub struct ScreenCtx<'a> {
    pub input: &'a GuiInput,
    pub vw: f32,
    pub vh: f32,
}

impl ScreenCtx<'_> {
    pub fn mouse(&self) -> Option<Vec2> {
        self.input.mouse
    }

    pub fn with_input<'b>(&self, input: &'b GuiInput) -> ScreenCtx<'b> {
        ScreenCtx {
            input,
            vw: self.vw,
            vh: self.vh,
        }
    }

    pub fn hovering(&self, x: f32, y: f32, w: f32, h: f32) -> bool {
        match self.input.mouse {
            Some(m) => m.x >= x && m.x < x + w && m.y >= y && m.y < y + h,
            None => false,
        }
    }
}
