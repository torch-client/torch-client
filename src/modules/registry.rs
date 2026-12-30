use std::ops::Range;

use super::attribute_swap::SwapMode;
use super::auto_armor::ArmorProtection;
use super::auto_bow::ShootMode;
use super::auto_cart::CartWeapon;
use super::auto_clicker::ClickMode;
use super::auto_eat::EatWhen;
use super::auto_mace::AimPoint;
use super::auto_mine::{FluidRule, InvFull, LowHealth, MineMode, ReachMode};
use super::auto_tool::ToolPrefer;
use super::auto_totem::TotemMode;
use super::auto_w_tap::TapMode;
use super::auto_web::WebShape;
use super::auto_wind_charge::WindTrigger;
use super::better_tooltips::{DEFAULT_DISPLAY as BETTER_TOOLTIPS_DISPLAY, DisplayWhen};
use super::builder::{BreakMode, BuildMode};
use super::criticals::CritMode;
use super::crystal_aura::{CrystalReplace, CrystalSwitch};
use super::elytra_fly::{ElytraMode, YawLock};
use super::escape_web::EscapeMode;
use super::esp::Shape;
use super::extra_hud::{Durability, Shown};
use super::farmer::Crop;
use super::flight::{AntiKick, FlyMode};
use super::fly_follower::FollowPosition;
use super::freecam::InputMode;
use super::fullbright::FullbrightMode;
use super::hotbar::HotbarSlot;
use super::inventory_tweaks::{AutoMove, ItemFilter};
use super::kill_aura::{AgeFilter, AttackItems, Priority, RotateMode, ShieldMode};
use super::list::BitList;
use super::lunge_swap::Carrier;
use super::mace_kill::MaceKillServer;
use super::mass_tpa::TpaSource;
use super::nametags::{Health, Sizing};
use super::ore_miner::OreSource;
use super::replay_recorder::ReplayFormat;
use super::scaffold::{BlockFilter, ScaffoldMode, Tower};
use super::seed_cracker::CrackMode;
use super::throws::ThrowRotate;
use crate::gui::keybinds::Bound;
use crate::lang::Key;
use bevy::input::keyboard::KeyCode;

#[derive(Clone, Copy)]
pub struct SettingDef {
    pub name: &'static str,
    pub name_key: Key,
    pub tip: &'static str,
    pub tip_key: Key,
    pub kind: Kind,
    pub show: Show,
}

impl SettingDef {
    pub fn label(&self) -> &'static str {
        self.name_key.or(self.name)
    }

    pub fn about(&self) -> &'static str {
        self.tip_key.or(self.tip)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(not(lua_mods), allow(dead_code))]
pub enum Show {
    Always,
    On(u8),
    Off(u8),
    Is(u8, u32),
    Any(&'static [Show]),
    All(&'static [Show]),
}

impl Show {
    pub const fn never(self) -> bool {
        matches!(self, Show::Any(list) if list.is_empty())
    }

    pub const fn is(slot: u16, options: &[u8]) -> Show {
        let mut mask = 0u32;
        let mut i = 0;
        while i < options.len() {
            mask |= 1 << options[i];
            i += 1;
        }
        Show::Is(offset_of(slot), mask)
    }
}

const fn offset_of(slot: u16) -> u8 {
    let mut i = 0;
    while i < COUNT {
        if slot >= BASE[i] && slot < BASE[i + 1] {
            return (slot - BASE[i]) as u8;
        }
        i += 1;
    }
    panic!("not a built-in setting slot")
}

#[derive(Clone, Copy)]
pub enum Kind {
    Toggle {
        on: bool,
    },
    Slider {
        min: f32,
        max: f32,
        value: f32,
        decimals: u8,
    },
    Range {
        min: f32,
        max: f32,
        low: f32,
        high: f32,
        decimals: u8,
        log: bool,
    },
    Enum {
        options: &'static [&'static str],
        keys: &'static [Key],
        index: u8,
    },
    List {
        list: &'static BitList,
    },
    Text {
        max_len: usize,
        default: &'static str,
        expand: bool,
        hint: &'static str,
        hint_key: Key,
    },
    Key {
        default: Bound,
    },
    Button {
        text: &'static str,
        text_key: Key,
        key: &'static str,
    },
}

pub fn option_label(options: &[&'static str], keys: &[Key], i: usize) -> &'static str {
    let Some(&english) = options.get(i) else {
        return "";
    };
    keys.get(i).map_or(english, |k| k.or(english))
}

pub trait Options: Copy + 'static {
    const NAMES: &'static [&'static str];
    const KEYS: &'static [Key];
    fn from_index(i: u8) -> Self;
}

macro_rules! options {
    (
        $(#[$m:meta])*
        $vis:vis enum $name:ident { $($(#[$vm:meta])* $v:ident = $label:literal),* $(,)? }
    ) => {
        $(#[$m])*
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        #[repr(u8)]
        $vis enum $name { $($(#[$vm])* $v),* }

        impl $crate::modules::registry::Options for $name {
            const NAMES: &'static [&'static str] = &[$($label),*];
            const KEYS: &'static [$crate::lang::Key] = &[$(
                $crate::lang::Key::of(concat!("options.", stringify!($name), ".", stringify!($v))),
            )*];
            fn from_index(i: u8) -> Self {
                const ALL: &[$name] = &[$($name::$v),*];
                ALL[(i as usize).min(ALL.len() - 1)]
            }
        }

        const _: &[$crate::lang::Key] = <$name as $crate::modules::registry::Options>::KEYS;
    };
}
pub(crate) use options;

pub mod handle {
    use std::marker::PhantomData;

    #[derive(Clone, Copy)]
    pub struct Toggle(pub(in crate::modules) u16);
    #[derive(Clone, Copy)]
    pub struct Slider(pub(in crate::modules) u16);
    #[derive(Clone, Copy)]
    pub struct Range(pub(in crate::modules) u16);
    #[derive(Clone, Copy)]
    pub struct Text(pub(in crate::modules) u16);
    #[derive(Clone, Copy)]
    pub struct Key(pub(in crate::modules) u16);
    #[derive(Clone, Copy)]
    pub struct Enum<T>(pub(in crate::modules) u16, PhantomData<T>);

    impl<T> Enum<T> {
        pub(in crate::modules) const fn new(slot: u16) -> Self {
            Enum(slot, PhantomData)
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[repr(u8)]
pub enum Mode {
    Legit = 0,
    Normal = 1,
    Blatant = 2,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Legit, Mode::Normal, Mode::Blatant];
    pub const NAMES: [&'static str; 3] = ["Legit", "Normal", "Blatant"];
    pub const KEYS: [Key; 3] = [
        Key::of("modules.mode.legit"),
        Key::of("modules.mode.normal"),
        Key::of("modules.mode.blatant"),
    ];

    #[cfg_attr(not(lua_mods), allow(dead_code))]
    pub fn label(self) -> &'static str {
        Self::KEYS[self as usize].get()
    }

    pub fn step(self, by: i8) -> Mode {
        let i = (self as i8 + by).clamp(0, Self::ALL.len() as i8 - 1);
        Self::ALL[i as usize]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Category {
    Combat,
    Render,
    World,
    Movement,
    Misc,
}

impl Category {
    pub const ALL: [Category; 5] = [
        Category::Combat,
        Category::Render,
        Category::World,
        Category::Movement,
        Category::Misc,
    ];

    pub fn name(self) -> &'static str {
        ["Combat", "Render", "World", "Movement", "Misc"][self as usize]
    }

    pub fn label(self) -> &'static str {
        Self::KEYS[self as usize].get()
    }

    pub(crate) const KEYS: [Key; 5] = [
        Key::of("modules.category.combat"),
        Key::of("modules.category.render"),
        Key::of("modules.category.world"),
        Key::of("modules.category.movement"),
        Key::of("modules.category.misc"),
    ];

    pub fn modules(self) -> impl Iterator<Item = &'static ModuleDef> {
        modules().filter(move |m| m.category == self)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ModuleIx(pub u16);

impl From<Id> for ModuleIx {
    #[inline(always)]
    fn from(id: Id) -> ModuleIx {
        ModuleIx(id as u16)
    }
}

#[derive(Clone, Copy)]
pub struct ModuleDef {
    pub id: ModuleIx,
    pub name: &'static str,
    pub name_key: Key,
    pub desc: &'static str,
    pub desc_key: Key,
    pub category: Category,
    pub mode: Mode,
    pub built: bool,
    first: u16,
    len: u16,
    #[cfg(lua_mods)]
    own: &'static [SettingDef],
}

const ALIASES: &[(&str, &[&str])] = &[("Esp", &["PlayerEsp"]), ("AutoWalk", &["AutoSprint"])];

impl ModuleDef {
    pub fn aliases(&self) -> &'static [&'static str] {
        ALIASES
            .iter()
            .find(|(n, _)| *n == self.name)
            .map_or(&[], |(_, a)| *a)
    }

    pub fn label(&self) -> &'static str {
        self.name_key.or(self.name)
    }

    pub fn about(&self) -> &'static str {
        self.desc_key.or(self.desc)
    }

    pub fn slots(&self) -> Range<usize> {
        self.first as usize..(self.first + self.len) as usize
    }

    pub fn settings(&self) -> &'static [SettingDef] {
        #[cfg(lua_mods)]
        if self.id.0 as usize >= COUNT {
            return self.own;
        }
        &SETTINGS[self.slots()]
    }
}

pub fn module(id: impl Into<ModuleIx>) -> &'static ModuleDef {
    let i = id.into().0 as usize;
    #[cfg(lua_mods)]
    if i >= COUNT {
        return &scripts().modules[i - COUNT];
    }
    &MODULES[i]
}

pub fn modules() -> impl Iterator<Item = &'static ModuleDef> {
    #[cfg(lua_mods)]
    let extra = scripts().modules;
    #[cfg(not(lua_mods))]
    let extra: &'static [ModuleDef] = &[];
    MODULES.iter().chain(extra).filter(|m| m.built)
}

pub fn module_count() -> usize {
    #[cfg(lua_mods)]
    return COUNT + scripts().modules.len();
    #[cfg(not(lua_mods))]
    COUNT
}

pub fn setting(slot: usize) -> Option<&'static SettingDef> {
    if slot < SETTING_COUNT {
        return Some(&SETTINGS[slot]);
    }
    #[cfg(lua_mods)]
    return scripts().settings.get(slot - SETTING_COUNT);
    #[cfg(not(lua_mods))]
    None
}

#[cfg(lua_mods)]
pub(super) struct Extra {
    pub name: &'static str,
    pub desc: &'static str,
    pub category: Category,
    pub mode: Mode,
    pub settings: Vec<SettingDef>,
}

#[cfg(lua_mods)]
pub(super) struct Scripts {
    pub modules: &'static [ModuleDef],
    pub settings: &'static [SettingDef],
}

#[cfg(lua_mods)]
static SCRIPTS: std::sync::atomic::AtomicPtr<Scripts> =
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());

#[cfg(lua_mods)]
static NO_SCRIPTS: Scripts = Scripts {
    modules: &[],
    settings: &[],
};

#[cfg(lua_mods)]
static GENERATION: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

#[cfg(lua_mods)]
pub(super) fn scripts() -> &'static Scripts {
    let table = SCRIPTS.load(std::sync::atomic::Ordering::Acquire);
    unsafe { table.as_ref() }.unwrap_or(&NO_SCRIPTS)
}

#[cfg(lua_mods)]
pub fn generation() -> u32 {
    GENERATION.load(std::sync::atomic::Ordering::Acquire)
}

#[cfg(lua_mods)]
pub(super) fn install(extra: Vec<Extra>) {
    let total: usize = extra.iter().map(|e| e.settings.len()).sum();
    assert!(
        COUNT + extra.len() <= u16::MAX as usize,
        "script modules overflow ModuleIx"
    );
    assert!(
        SETTING_COUNT + total <= u16::MAX as usize,
        "script settings overflow a slot"
    );

    let settings: &'static [SettingDef] = extra
        .iter()
        .flat_map(|e| e.settings.iter().copied())
        .collect::<Vec<_>>()
        .leak();
    let mut modules = Vec::with_capacity(extra.len());
    let mut at = 0;
    for (k, e) in extra.iter().enumerate() {
        let len = e.settings.len();
        modules.push(ModuleDef {
            id: ModuleIx((COUNT + k) as u16),
            name: e.name,
            name_key: Key::NONE,
            desc: e.desc,
            desc_key: Key::NONE,
            category: e.category,
            mode: e.mode,
            built: true,
            first: (SETTING_COUNT + at) as u16,
            len: len as u16,
            own: &settings[at..at + len],
        });
        at += len;
    }
    let table = Box::into_raw(Box::new(Scripts {
        modules: modules.leak(),
        settings,
    }));
    SCRIPTS.store(table, std::sync::atomic::Ordering::Release);
    GENERATION.fetch_add(1, std::sync::atomic::Ordering::Release);
}

macro_rules! one {
    ($x:tt) => {
        1
    };
}

macro_rules! kind {
    ($index:ident $konst:ident; Enum<$t:ty> { default: $d:expr }) => {
        Kind::Enum {
            options: <$t as Options>::NAMES,
            keys: <$t as Options>::KEYS,
            index: $d as u8,
        }
    };
    ($index:ident $konst:ident; Button { $($b:tt)* }) => {
        Kind::Button {
            text_key: Key::of(concat!("modules.", stringify!($index), ".", stringify!($konst), ".text")),
            $($b)*
        }
    };
    ($index:ident $konst:ident; Text { $($b:tt)* }) => {
        Kind::Text {
            hint_key: Key::of(concat!("modules.", stringify!($index), ".", stringify!($konst), ".hint")),
            $($b)*
        }
    };
    ($index:ident $konst:ident; $v:ident { $($b:tt)* }) => {
        Kind::$v { $($b)* }
    };
}

macro_rules! show {
    () => {
        Show::Always
    };
    ($e:expr) => {
        $e
    };
}

macro_rules! handles {
    ($id:ident; $n:expr;) => {};
    ($id:ident; $n:expr; $konst:ident Enum<$t:ty>; $($rest:tt)*) => {
        pub const $konst: handle::Enum<$t> = handle::Enum::new(slot(Id::$id, $n));
        handles!($id; $n + 1; $($rest)*);
    };
    ($id:ident; $n:expr; $konst:ident List; $($rest:tt)*) => {
        handles!($id; $n + 1; $($rest)*);
    };
    ($id:ident; $n:expr; $konst:ident Button; $($rest:tt)*) => {
        handles!($id; $n + 1; $($rest)*);
    };
    ($id:ident; $n:expr; $konst:ident $v:ident; $($rest:tt)*) => {
        pub const $konst: handle::$v = handle::$v(slot(Id::$id, $n));
        handles!($id; $n + 1; $($rest)*);
    };
}

macro_rules! modules {
    ($(
        $id:ident / $index:ident: $cat:ident, $mode:ident, $desc:literal $(if built($($built:tt)*))? {
            $($konst:ident: $sname:literal, $tip:literal, $v:ident $(<$t:ty>)? { $($body:tt)* } $(if $show:expr)?;)*
        }
    )*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        #[repr(u8)]
        pub enum Id { $($id),* }

        pub const COUNT: usize = 0 $(+ one!($id))*;

        impl Id {
            #[cfg(test)]
            pub const ALL: [Id; COUNT] = [$(Id::$id),*];
        }

        pub static MODULES: [ModuleDef; COUNT] = [$(
            ModuleDef {
                id: ModuleIx(Id::$id as u16),
                name: stringify!($id),
                name_key: Key::of(concat!("modules.", stringify!($index), ".name")),
                desc: $desc,
                desc_key: Key::of(concat!("modules.", stringify!($index), ".desc")),
                category: Category::$cat,
                mode: Mode::$mode,
                built: true $(&& cfg!($($built)*))?,
                first: BASE[Id::$id as usize],
                len: LENS[Id::$id as usize],
                #[cfg(lua_mods)]
                own: &[],
            },
        )*];

        const LENS: [u16; COUNT] = [$(0 $(+ one!($konst))*),*];

        pub static SETTINGS: [SettingDef; SETTING_COUNT] = [$($(
            SettingDef {
                name: $sname,
                name_key: Key::of(concat!("modules.", stringify!($index), ".", stringify!($konst), ".name")),
                tip: $tip,
                tip_key: Key::of(concat!("modules.", stringify!($index), ".", stringify!($konst), ".tip")),
                kind: kind!($index $konst; $v $(<$t>)? { $($body)* }),
                show: show!($($show)?),
            },
        )*)*];

        $(
            #[doc = concat!("Handles to ", stringify!($id), "'s settings.")]
            pub mod $index {
                #[allow(unused_imports)]
                use super::*;
                handles!($id; 0; $($konst $v $(<$t>)?;)*);
            }
        )*
    };
}

const BASE: [u16; COUNT + 1] = {
    let mut b = [0; COUNT + 1];
    let mut i = 0;
    while i < COUNT {
        b[i + 1] = b[i] + LENS[i];
        i += 1;
    }
    b
};

pub const SETTING_COUNT: usize = BASE[COUNT] as usize;

const fn slot(id: Id, n: u16) -> u16 {
    BASE[id as usize] + n
}

const TOTEM_CHECKS: Show = Show::Any(&[
    Show::is(auto_totem::MODE.0, &[TotemMode::Smart as u8]),
    Show::On(offset_of(auto_totem::MAINHAND.0)),
]);

const fn turns(rotate: u16) -> Show {
    Show::is(
        rotate,
        &[ThrowRotate::Legit as u8, ThrowRotate::Silent as u8],
    )
}

const fn turns_camera(rotate: u16) -> Show {
    Show::is(rotate, &[ThrowRotate::Legit as u8])
}

const WIND_CHARGE_TURN: Show = turns(auto_wind_charge::ROTATE.0);
const WIND_CHARGE_WINDOW: Show =
    Show::is(auto_wind_charge::TRIGGER.0, &[WindTrigger::DoubleTap as u8]);
const WIND_CHARGE_KEY: Show = Show::is(auto_wind_charge::TRIGGER.0, &[WindTrigger::Key as u8]);
const WIND_CHARGE_LEGIT: Show = turns_camera(auto_wind_charge::ROTATE.0);
const INVENTORY_MOVE_ARROWS: Show = Show::On(offset_of(inventory_move::ARROWS.0));
const PEARL_CATCH_TURN: Show = turns(pearl_catch::ROTATE.0);
const PEARL_CATCH_LEGIT: Show = turns_camera(pearl_catch::ROTATE.0);
const AUTO_POTION_TURN: Show = turns(auto_potion::ROTATE.0);
const ESCAPE_WEB_TURN: Show = turns(escape_web::ROTATE.0);
const ESCAPE_WEB_LEGIT: Show = turns_camera(escape_web::ROTATE.0);
const AUTO_CLUTCH_TURN: Show = turns(auto_clutch::ROTATE.0);
const AUTO_POTION_REFILL: Show = Show::On(offset_of(auto_potion::REFILL.0));

const AUTO_ARMOR_BREAK: Show = Show::On(offset_of(auto_armor::ANTI_BREAK.0));
const AUTO_ARMOR_LEGIT: Show = Show::Off(offset_of(auto_armor::ILLEGIT.0));

const AUTO_WEB_TURN: Show = turns(auto_web::ROTATE.0);
const AUTO_WEB_SILENT: Show = Show::is(auto_web::ROTATE.0, &[ThrowRotate::Silent as u8]);
const AUTO_WEB_SNAP: Show = Show::is(auto_web::ROTATE.0, &[ThrowRotate::Snap as u8]);
const AUTO_WEB_SWITCH: Show = Show::On(offset_of(auto_web::SWITCH.0));

const SCAFFOLD_LEGIT: Show = Show::is(scaffold::MODE.0, &[ScaffoldMode::Legit as u8]);
const SCAFFOLD_BRIDGE: Show = Show::is(
    scaffold::MODE.0,
    &[
        ScaffoldMode::GodBridge as u8,
        ScaffoldMode::TellyBridge as u8,
    ],
);
const SCAFFOLD_TELLY: Show = Show::is(scaffold::MODE.0, &[ScaffoldMode::TellyBridge as u8]);
const SCAFFOLD_BLATANT: Show = Show::is(scaffold::MODE.0, &[ScaffoldMode::Blatant as u8]);
const SCAFFOLD_FILTERED: Show = Show::is(
    scaffold::BLOCKS.0,
    &[BlockFilter::Blacklist as u8, BlockFilter::Whitelist as u8],
);

const CRYSTAL_MACRO_HIDE: Show = Show::is(
    crystal_macro::REPLACE.0,
    &[CrystalReplace::Fast as u8, CrystalReplace::SameTick as u8],
);
const CRYSTAL_AURA_HIDE: Show = Show::is(
    crystal_aura::REPLACE.0,
    &[CrystalReplace::Fast as u8, CrystalReplace::SameTick as u8],
);

const AUTO_TOOL_KEEP: Show = Show::On(offset_of(auto_tool::ANTI_BREAK.0));
const AUTO_TOOL_LIST: Show = Show::is(
    auto_tool::FILTER.0,
    &[ItemFilter::Only as u8, ItemFilter::Except as u8],
);

const EXTRA_HUD_WARN: Show = Show::On(offset_of(extra_hud::WARNING.0));
const EXTRA_HUD_EMPTY: Show = Show::is(
    extra_hud::SHOWN.0,
    &[Shown::Always as u8, Shown::IfAny as u8],
);

const BETTER_TOOLTIPS_KEYBIND: Show = Show::is(
    better_tooltips::DISPLAY_WHEN.0,
    &[DisplayWhen::Keybind as u8],
);
const BETTER_TOOLTIPS_MAPS: Show = Show::On(offset_of(better_tooltips::MAPS.0));

const ANTI_AFK_SPIN: Show = Show::On(offset_of(anti_afk::SPIN.0));
const ANTI_AFK_LEAVE: Show = Show::On(offset_of(anti_afk::LEAVE.0));
const ANTI_AFK_PLAYERS: Show = Show::All(&[
    ANTI_AFK_LEAVE,
    Show::On(offset_of(anti_afk::LEAVE_PLAYERS.0)),
]);

const AUTO_CLICKER_LEFT: Show = Show::is(auto_clicker::LEFT.0, &[ClickMode::Click as u8]);
const AUTO_CLICKER_RIGHT: Show = Show::is(auto_clicker::RIGHT.0, &[ClickMode::Click as u8]);
const FAST_USE_LISTED: Show = Show::is(
    fast_use::FILTER.0,
    &[ItemFilter::Only as u8, ItemFilter::Except as u8],
);
const BETTER_CHAT_COMPACT: Show = Show::On(offset_of(better_chat::COMPACT.0));
const BETTER_CHAT_STAMPS: Show = Show::On(offset_of(better_chat::TIMESTAMPS.0));
const BETTER_CHAT_LONGER: Show = Show::On(offset_of(better_chat::LONGER_HISTORY.0));
const BETTER_CHAT_FILTER: Show = Show::On(offset_of(better_chat::FILTER.0));
const BETTER_CHAT_MENTIONS: Show = Show::On(offset_of(better_chat::MENTIONS.0));

const FLIGHT_VELOCITY: Show = Show::is(flight::MODE.0, &[FlyMode::Velocity as u8]);
const FLIGHT_SCROLL: Show = Show::On(offset_of(flight::SCROLL_BOOST.0));
const FLY_FOLLOWER_ORBIT: Show = Show::is(fly_follower::POSITION.0, &[FollowPosition::Orbit as u8]);
const FLY_FOLLOWER_CATCH_UP: Show = Show::On(offset_of(fly_follower::CATCH_UP.0));
const DASH_AUTO: Show = Show::On(offset_of(dash::AUTO_BOOST.0));
const LUNGE_SWAP_SETTLE: Show = Show::is(lunge_swap::CARRIER.0, &[Carrier::Empty as u8]);

const SWAP_SIMPLE: Show = Show::is(attribute_swap::MODE.0, &[SwapMode::Simple as u8]);
const HITBOX_WEAPONS: Show = Show::On(offset_of(hitboxes::ONLY_ON_WEAPON.0));
const SWAP_SMART: Show = Show::is(attribute_swap::MODE.0, &[SwapMode::Smart as u8]);
const SWAP_BACK_ON: Show = Show::On(offset_of(attribute_swap::SWAP_BACK.0));
const SWAP_SWORD: Show = Show::All(&[
    SWAP_SMART,
    Show::On(offset_of(attribute_swap::SWORD_SWAPPING.0)),
]);
const SWAP_MACE: Show = Show::All(&[
    SWAP_SMART,
    Show::On(offset_of(attribute_swap::MACE_SWAPPING.0)),
]);
const SWAP_SPEAR: Show = Show::All(&[
    SWAP_SMART,
    Show::On(offset_of(attribute_swap::SPEAR_SWAPPING.0)),
]);
const SWAP_SPEAR_HITBOX: Show = Show::All(&[
    SWAP_SPEAR,
    Show::On(offset_of(attribute_swap::SPEAR_HITBOX.0)),
]);
const SWAP_OTHER: Show = Show::All(&[
    SWAP_SMART,
    Show::On(offset_of(attribute_swap::OTHER_SWAPPING.0)),
]);
const SWAP_WEAPONS: Show = Show::On(offset_of(attribute_swap::ONLY_ON_WEAPON.0));

const HARD_PARKOUR_SHOW: Show = Show::Any(&[]);

const NAME_PROTECT_OTHERS: Show = Show::On(offset_of(name_protect::OTHERS.0));

const CLIENT_SPOOF_PACKS: Show = Show::On(offset_of(client_spoof::FAKE_PACKS.0));
const CLIENT_SPOOF_SCALE: Show = Show::All(&[
    CLIENT_SPOOF_PACKS,
    Show::On(offset_of(client_spoof::SCALE.0)),
]);

const UI_UTILS_BYPASS: Show = Show::On(offset_of(ui_utils::BYPASS_PACK.0));

const ELYTRA_STEERED: Show = Show::is(
    elytra_fly::MODE.0,
    &[ElytraMode::Vanilla as u8, ElytraMode::Packet as u8],
);
const ELYTRA_NOT_BOUNCE: Show = Show::is(
    elytra_fly::MODE.0,
    &[
        ElytraMode::Vanilla as u8,
        ElytraMode::Packet as u8,
        ElytraMode::Pitch40 as u8,
    ],
);
const ELYTRA_PITCH40: Show = Show::is(elytra_fly::MODE.0, &[ElytraMode::Pitch40 as u8]);
const ELYTRA_BOUNCE: Show = Show::is(elytra_fly::MODE.0, &[ElytraMode::Bounce as u8]);
const ELYTRA_ACCELERATION: Show = Show::All(&[
    ELYTRA_STEERED,
    Show::On(offset_of(elytra_fly::ACCELERATION.0)),
]);
const ELYTRA_CRASH: Show = Show::All(&[
    ELYTRA_NOT_BOUNCE,
    Show::On(offset_of(elytra_fly::NO_CRASH.0)),
]);
const ELYTRA_YAW: Show = Show::All(&[
    ELYTRA_BOUNCE,
    Show::is(elytra_fly::YAW_LOCK.0, &[YawLock::Simple as u8]),
]);
const ELYTRA_PITCH: Show =
    Show::All(&[ELYTRA_BOUNCE, Show::On(offset_of(elytra_fly::PITCH_LOCK.0))]);
const ELYTRA_RESTART: Show =
    Show::All(&[ELYTRA_BOUNCE, Show::On(offset_of(elytra_fly::RESTART.0))]);
const ELYTRA_PILOT: Show = Show::All(&[
    ELYTRA_STEERED,
    Show::On(offset_of(elytra_fly::AUTO_PILOT.0)),
]);
const ELYTRA_FIREWORKS: Show = Show::All(&[
    ELYTRA_STEERED,
    Show::On(offset_of(elytra_fly::AUTO_PILOT.0)),
    Show::On(offset_of(elytra_fly::USE_FIREWORKS.0)),
]);

const AIR_PLACE_RANGE: Show = Show::On(offset_of(air_place::CUSTOM_RANGE.0));

const COORD_LOGGER_LINE: Show = Show::On(offset_of(coord_logger::LINE.0));

const WORLD_DOWNLOAD_RADIUS: Show = Show::Off(offset_of(world_download::LOADED.0));

const AUTO_MINE_AREA: Show = Show::is(auto_mine::MODE.0, &[MineMode::Area as u8]);
const AUTO_MINE_CORRIDOR: Show = Show::is(auto_mine::MODE.0, &[MineMode::Corridor as u8]);
const AUTO_MINE_FLUIDS: Show = Show::is(
    auto_mine::MODE.0,
    &[MineMode::Corridor as u8, MineMode::Area as u8],
);
const AUTO_MINE_DISCONNECT: Show =
    Show::is(auto_mine::LOW_HEALTH.0, &[LowHealth::Disconnect as u8]);

const ORE_MINER_DISCONNECT: Show =
    Show::is(ore_miner::LOW_HEALTH.0, &[LowHealth::Disconnect as u8]);

const AUTO_BUILD_FAST: Show = Show::is(builder::MODE.0, &[BuildMode::Fast as u8]);

const AUTO_SIGN_DELAY: Show = Show::On(offset_of(auto_sign::DELAY.0));

const AUTO_BUILD_FLUIDS: Show = Show::On(offset_of(builder::FLUIDS.0));

const CRITICALS_ACTS: Show = Show::is(
    criticals::MODE.0,
    &[
        CritMode::Packet as u8,
        CritMode::Bypass as u8,
        CritMode::Jump as u8,
        CritMode::MiniJump as u8,
    ],
);

const MASS_TPA_CUSTOM: Show = Show::is(mass_tpa::MODE.0, &[TpaSource::Custom as u8]);
const MASS_TPA_NAMED: Show = Show::is(
    mass_tpa::MODE.0,
    &[
        TpaSource::Auto as u8,
        TpaSource::Completion as u8,
        TpaSource::Tablist as u8,
    ],
);

const CRITICALS_SMASH: Show = Show::On(offset_of(criticals::SMASH.0));
const CRITICALS_HOP: Show =
    Show::All(&[CRITICALS_SMASH, Show::Off(offset_of(criticals::ONE_HIT.0))]);

const MACE_KILL_OFFSET: Show = Show::On(offset_of(mace_kill::OFFSET.0));
const MACE_KILL_PAPER: Show = Show::is(mace_kill::SERVER.0, &[MaceKillServer::Paper as u8]);
const MACE_KILL_TOTEM: Show =
    Show::All(&[MACE_KILL_PAPER, Show::On(offset_of(mace_kill::TOTEM.0))]);

const KILL_AURA_WEAPONS: Show = Show::is(kill_aura::HOLDING.0, &[AttackItems::Weapons as u8]);
const KILL_AURA_TURN: Show = Show::is(
    kill_aura::ROTATE.0,
    &[RotateMode::Camera as u8, RotateMode::Silent as u8],
);
const KILL_AURA_SENT: Show = Show::is(
    kill_aura::ROTATE.0,
    &[RotateMode::Silent as u8, RotateMode::Snap as u8],
);
const KILL_AURA_PICKS: Show = Show::is(
    kill_aura::ROTATE.0,
    &[
        RotateMode::Camera as u8,
        RotateMode::Silent as u8,
        RotateMode::Snap as u8,
    ],
);
const KILL_AURA_SNAP: Show = Show::is(kill_aura::ROTATE.0, &[RotateMode::Snap as u8]);
const KILL_AURA_MULTI: Show = Show::All(&[KILL_AURA_SNAP, Show::On(offset_of(kill_aura::MULTI.0))]);
const KILL_AURA_TELEPORT: Show =
    Show::All(&[KILL_AURA_SNAP, Show::On(offset_of(kill_aura::TELEPORT.0))]);

const TYPED_MAX: &[(u16, f32)] = &[
    (auto_mine::HEALTH.0, i16::MAX as f32),
    (ore_miner::HEALTH.0, i16::MAX as f32),
    (sound_esp::DURATION.0, 86_400.0),
];

const SECTIONS: &[(u16, Key)] = &[
    (
        slot(Id::CrystalAura, 0),
        Key::of("clickgui.section.general"),
    ),
    (crystal_aura::PLACE.0, Key::of("clickgui.section.place")),
    (crystal_aura::BREAK.0, Key::of("clickgui.section.break")),
    (
        crystal_aura::FACE_PLACE.0,
        Key::of("clickgui.section.face_place"),
    ),
    (crystal_aura::SWITCH.0, Key::of("clickgui.section.switch")),
    (crystal_aura::TURN.0, Key::of("clickgui.section.rotation")),
    (crystal_aura::PAUSE_EAT.0, Key::of("clickgui.section.pause")),
    (crystal_aura::FEEDBACK.0, Key::of("clickgui.section.render")),
    (slot(Id::KillAura, 0), Key::of("clickgui.section.general")),
    (kill_aura::ROTATE.0, Key::of("clickgui.section.rotation")),
    (kill_aura::AUTO_SWITCH.0, Key::of("clickgui.section.switch")),
    (kill_aura::SHIELD.0, Key::of("clickgui.section.attack")),
    (kill_aura::RANGE.0, Key::of("clickgui.section.targeting")),
    (kill_aura::PAUSE_LAG.0, Key::of("clickgui.section.pause")),
    (kill_aura::TPS_SYNC.0, Key::of("clickgui.section.timing")),
    (kill_aura::RENDER.0, Key::of("clickgui.section.render")),
    (slot(Id::AutoWeb, 0), Key::of("clickgui.section.general")),
    (auto_web::PRIORITY.0, Key::of("clickgui.section.targeting")),
    (auto_web::ROTATE.0, Key::of("clickgui.section.rotation")),
    (auto_web::RANGE.0, Key::of("clickgui.section.place")),
    (auto_web::SWITCH.0, Key::of("clickgui.section.switch")),
    (auto_web::FEEDBACK.0, Key::of("clickgui.section.render")),
    (slot(Id::AutoCart, 0), Key::of("clickgui.section.general")),
    (
        auto_cart::DELAY.0 + 1,
        Key::of("clickgui.section.targeting"),
    ),
    (auto_cart::TURN.0, Key::of("clickgui.section.rotation")),
    (auto_cart::SWAP_BACK.0, Key::of("clickgui.section.items")),
    (auto_cart::IMPRISON.0, Key::of("clickgui.section.tactics")),
    (auto_cart::FEEDBACK.0, Key::of("clickgui.section.render")),
    (slot(Id::NoRender, 0), Key::of("clickgui.section.overlay")),
    (no_render::BOSS_BARS.0, Key::of("clickgui.section.hud")),
    (no_render::FOG.0, Key::of("clickgui.section.world")),
    (
        slot(Id::InventoryTweaks, 0),
        Key::of("clickgui.section.containers"),
    ),
    (
        inventory_tweaks::SORT.0,
        Key::of("clickgui.section.sorting"),
    ),
    (
        inventory_tweaks::SHIFT_DRAG.0,
        Key::of("clickgui.section.mouse"),
    ),
    (
        inventory_tweaks::UNCAP_BUNDLE.0 + 1,
        Key::of("clickgui.section.anti_drop"),
    ),
    (
        inventory_tweaks::NO_DROP_OVERRIDE.0 + 1,
        Key::of("clickgui.section.auto_drop"),
    ),
    (slot(Id::ElytraFly, 0), Key::of("clickgui.section.general")),
    (
        elytra_fly::PITCH40_LOWER.0,
        Key::of("clickgui.section.pitch40"),
    ),
    (elytra_fly::AUTO_JUMP.0, Key::of("clickgui.section.bounce")),
    (elytra_fly::REPLACE.0, Key::of("clickgui.section.inventory")),
    (
        elytra_fly::AUTO_PILOT.0,
        Key::of("clickgui.section.auto_pilot"),
    ),
    (
        slot(Id::AttributeSwap, 0),
        Key::of("clickgui.section.general"),
    ),
    (
        attribute_swap::SHIELD_BREAKER.0,
        Key::of("clickgui.section.swapping"),
    ),
    (
        attribute_swap::FIRE_ASPECT.0,
        Key::of("clickgui.section.sword"),
    ),
    (
        attribute_swap::REGULAR_MACE.0,
        Key::of("clickgui.section.mace"),
    ),
    (
        attribute_swap::IMPALING.0,
        Key::of("clickgui.section.other"),
    ),
    (attribute_swap::LUNGE.0, Key::of("clickgui.section.spear")),
    (
        attribute_swap::ONLY_ON_WEAPON.0,
        Key::of("clickgui.section.weapon_filter"),
    ),
];

pub fn section(slot: usize) -> Option<Key> {
    if cfg!(feature = "module_panel") {
        return None;
    }
    SECTIONS
        .iter()
        .find(|(first, _)| *first as usize == slot)
        .map(|(_, title)| *title)
}

const LOG_SLIDERS: &[u16] = &[sound_esp::DURATION.0, nametags::MAX_TAGS.0];

pub fn slider_log(slot: usize) -> bool {
    LOG_SLIDERS.iter().any(|&s| s as usize == slot)
}

pub fn typed_max(slot: usize, max: f32) -> f32 {
    TYPED_MAX
        .iter()
        .find(|(s, _)| *s as usize == slot)
        .map_or(max, |(_, m)| *m)
}

const NAMETAGS_ARMOR: Show = Show::Any(&[
    Show::On(offset_of(nametags::ARMOR.0)),
    Show::On(offset_of(nametags::HELD.0)),
]);
const ESP_ENTITIES: Show = Show::On(offset_of(esp::ENTITIES.0));
const NAMETAGS_ITEMS: Show = Show::On(offset_of(nametags::ITEMS.0));

const NAMETAGS_CULL: Show = Show::On(offset_of(nametags::CULL.0));

modules! {
    TriggerBot / trigger_bot: Combat, Normal,
        "Attacks whatever the crosshair is on, as fast as you could" {
        TARGETS: "Targets",
            "Which entity kinds count as a target, shared with AimAssist",
            List { list: &super::entities::LIST };
        DELAY: "Delay",
            "Milliseconds between swings, rolled fresh inside this range every time",
            Range { min: 0.0, max: 250.0, low: 45.0, high: 110.0, decimals: 0, log: false };
        WAIT_FOR_COOLDOWN: "Wait for cooldown",
            "Only swing once the attack indicator has fully recharged",
            Toggle { on: true };
        REQUIRE_WEAPON: "Require weapon",
            "Only swing while holding a sword, axe, mace or trident",
            Toggle { on: false };
        PAUSE_USE: "Pause on use",
            "Wait while you eat, drink, block or draw a bow",
            Toggle { on: true };
    }

    AimAssist / aim_assist: Combat, Normal,
        "Helps your aim onto the target nearest your crosshair" {
        TARGETS: "Targets",
            "Which entity kinds may be aimed at, shared with TriggerBot",
            List { list: &super::entities::LIST };
        RANGE: "Range",
            "How far away in blocks a target may be",
            Slider { min: 1.0, max: 12.0, value: 5.0, decimals: 1 };
        FOV: "FOV",
            "Width in degrees of the cone ahead of you a target has to be inside",
            Slider { min: 5.0, max: 180.0, value: 90.0, decimals: 0 };
        STRENGTH: "Strength",
            "Percent of your own mouse movement added on top of it toward the target, so 100 turns twice as fast",
            Slider { min: 0.0, max: 300.0, value: 175.0, decimals: 0 };
        FRICTION: "Friction",
            "Percent of your own mouse movement swallowed when you drag off a target, full on it and none at the edge of the cone",
            Slider { min: 0.0, max: 90.0, value: 55.0, decimals: 0 };
        PULL: "Pull",
            "Degrees per second it turns toward the target with your mouse still, 0 for off",
            Slider { min: 0.0, max: 360.0, value: 120.0, decimals: 0 };
        REACTION: "Reaction",
            "Milliseconds a newly acquired target is left alone for, rolled inside this range",
            Range { min: 0.0, max: 400.0, low: 40.0, high: 120.0, decimals: 0, log: false };
        CLICK_ONLY: "Click only",
            "Only help while the attack button is held",
            Toggle { on: false };
        IGNORE_WALLS: "Ignore walls",
            "Keep pulling toward a target that has stepped behind blocks",
            Toggle { on: false };
    }

    AutoBow / auto_bow: Combat, Normal,
        "Aims your bow or crossbow where the shot will land on the target, and can fire it for you" {
        TARGETS: "Targets",
            "Which entity kinds may be aimed at, shared with TriggerBot and AimAssist",
            List { list: &super::entities::LIST };
        RANGE: "Range",
            "Blocks from your eye to the target's hitbox",
            Slider { min: 5.0, max: 100.0, value: 40.0, decimals: 0 };
        FOV: "FOV",
            "Width in degrees of the cone around your view a target must be inside, 360 for anywhere",
            Slider { min: 10.0, max: 360.0, value: 120.0, decimals: 0 };
        LOCK_DELAY: "Lock delay",
            "Milliseconds a new target is outlined before the aim turns to it or a shot goes out, rolled inside this range",
            Range { min: 0.0, max: 1000.0, low: 100.0, high: 250.0, decimals: 0, log: false };
        TURN: "Turn speed",
            "Degrees per second the camera may turn, rolled fresh inside this range for every target",
            Range { min: 60.0, max: 1200.0, low: 250.0, high: 400.0, decimals: 0, log: false };
        CHARGE: "Charge",
            "Bow draw in ticks the aim is worked out for and Auto shoot waits for. 20 is a full draw. A crossbow is ready once loaded",
            Slider { min: 3.0, max: 20.0, value: 20.0, decimals: 0 };
        LEAD: "Lead target",
            "Aim where a moving target will be when the shot gets there, worked out from its speed, the ground around it, the flight and your ping. Off aims at where it is now",
            Toggle { on: false };
        SHOOT: "Auto shoot",
            "Off leaves firing to you. Release fires for you while you hold right click, once the shot will land. Full draws or loads and fires on its own",
            Enum<ShootMode> { default: ShootMode::Off };
        THROUGH_WALLS: "Through walls",
            "Aim at a target with blocks in between. Auto shoot still waits for a clear flight",
            Toggle { on: false };
        RENDER: "Highlight",
            "Outline the target's hitbox",
            Toggle { on: true };
    }

    AutoMace / auto_mace: Combat, Normal,
        "Smashes the nearest target with your mace while you fall. Hold your sword; the mace is swapped in only for the hit" {
        TARGETS: "Targets",
            "Which entity kinds may be hit, shared with TriggerBot and AimAssist",
            List { list: &super::entities::LIST };
        MIN_FALL: "Min fall",
            "Blocks fallen before it swings. The server only smashes past 1.5",
            Slider { min: 1.5, max: 20.0, value: 3.0, decimals: 1 };
        RANGE: "Range",
            "Blocks from your eye to the target's hitbox, where vanilla reach is 3",
            Slider { min: 1.0, max: 6.0, value: 3.0, decimals: 1 };
        FOV: "FOV",
            "Width in degrees of the cone around your view a target must be inside, 360 for anywhere",
            Slider { min: 30.0, max: 360.0, value: 360.0, decimals: 0 };
        COOLDOWN: "Charge",
            "Percent the held item's attack should have recharged. Over 90 lands a critical hit. Waited for while the fall allows, else it smashes anyway at the last tick in reach",
            Slider { min: 0.0, max: 100.0, value: 95.0, decimals: 0 };
        WAIT_CHARGE: "Wait for charge",
            "Never swing short of Cooldown, even when the fall ends first. Off smashes anyway",
            Toggle { on: false };
        ATTRIBUTE_SWAP: "Attribute swap",
            "Only acts while you hold the mace. With a target near and too little fall left to charge it, hold a sword or an empty slot, which recharge faster, until the hit. The smash keeps that charge",
            Toggle { on: false };
        STOP_SPRINT: "Stop sprint",
            "Let go of forward for the ticks before a planned critical hit so the sprint ends, as releasing W does. The server refuses a crit while sprinting",
            Toggle { on: true };
        SILENT: "Silent",
            "Turn the look sent to the server, a tick before the hit, and leave the camera alone. Off turns the camera",
            Toggle { on: false };
        TURN: "Turn speed",
            "Degrees per second the aim may travel, rolled fresh inside this range for every target",
            Range { min: 90.0, max: 1800.0, low: 600.0, high: 1000.0, decimals: 0, log: false };
        AIM: "Aim point",
            "Where on the hitbox the aim goes. Nearest turns the least but aims near the edge, so Body is steadier",
            Enum<AimPoint> { default: AimPoint::Body };
        MOVE_FIX: "Move fix",
            "While the sent look is off your camera, re-pick the walk keys so you keep heading the same way",
            Toggle { on: true };
        SLOT: "Mace slot",
            "Hotbar slot the mace is taken from. Auto keeps a held one, else takes the first",
            Enum<HotbarSlot> { default: HotbarSlot::Auto };
        SWAP_BACK: "Swap back",
            "Go back to the item you were holding once the hit is sent",
            Toggle { on: true };
        WALLS: "Through walls",
            "Hit a target with blocks in between, which no hand could aim at",
            Toggle { on: false };
        STEER: "Steer",
            "Pick the walk keys while you fall so you come down on the target. Holding back, left or right keeps them yours",
            Toggle { on: false };
        STUN: "Stun slam",
            "When the target's shield is up and an axe is in your hotbar, hit with the axe first to disable the shield, then with the mace on the next tick",
            Toggle { on: false };
        FEEDBACK: "Feedback",
            "Say over the hotbar how each hit went",
            Toggle { on: true };
    }

    LungeSwap / lunge_swap: Combat, Normal,
        "Stabs with a Lunge spear from another hotbar slot, at the attack speed of the item you hold" {
        SPEAR: "Spear slot",
            "Hotbar slot the Lunge spear is taken from. Auto keeps a held one, else takes the first",
            Enum<HotbarSlot> { default: HotbarSlot::Auto };
        CARRIER: "Carrier",
            "Empty slot needs a free hotbar slot and has the server hold an empty hand for the Settle ticks, which charges at once. Held item waits on the held item's own charge",
            Enum<Carrier> { default: Carrier::Empty };
        SETTLE: "Settle",
            "Ticks the server holds the empty slot before the stab",
            Slider { min: 1.0, max: 5.0, value: 1.0, decimals: 0 } if LUNGE_SWAP_SETTLE;
        KEY: "Key",
            "Stabs once per press, with no screen open",
            Key { default: Bound::Key(KeyCode::KeyG) };
    }

    AttributeSwap / attribute_swap: Combat, Normal,
        "Swaps to another hotbar slot when you attack, so the hit carries that item's enchantments" {
        MODE: "Mode",
            "Simple swaps to Target slot. Smart picks the hotbar item whose enchantments suit the target best",
            Enum<SwapMode> { default: SwapMode::Simple };
        TARGET_SLOT: "Target slot",
            "Hotbar slot to swap to",
            Slider { min: 1.0, max: 9.0, value: 1.0, decimals: 0 } if SWAP_SIMPLE;
        SWAP_ON_MISS: "Swap on miss",
            "Swap on every swing, a swing at nothing included. Useful for lunging with a spear",
            Toggle { on: false } if SWAP_SIMPLE;
        SWAP_BACK: "Swap back",
            "Go back to the slot you were on after Swap back delay",
            Toggle { on: true };
        SWAP_BACK_DELAY: "Swap back delay",
            "Ticks to wait before swapping back. At 0 the swap back follows the tick the hit went out in",
            Slider { min: 0.0, max: 20.0, value: 2.0, decimals: 0 } if SWAP_BACK_ON;
        SHIELD_BREAKER: "Shield breaker",
            "Swap to an axe when the target is blocking with a shield",
            Toggle { on: true } if SWAP_SMART;
        DURABILITY_SAVER: "Durability saver",
            "Prefer an item that takes no damage, an empty hand included, so your weapon keeps its durability",
            Toggle { on: true } if SWAP_SMART;
        SWORD_SWAPPING: "Sword swapping",
            "Weigh sword enchantments",
            Toggle { on: true } if SWAP_SMART;
        MACE_SWAPPING: "Mace swapping",
            "Weigh mace enchantments",
            Toggle { on: true } if SWAP_SMART;
        SPEAR_SWAPPING: "Spear swapping",
            "Swap to a spear for its reach, or to a Lunge spear to travel",
            Toggle { on: true } if SWAP_SMART;
        OTHER_SWAPPING: "Other swapping",
            "Weigh Impaling",
            Toggle { on: true } if SWAP_SMART;
        FIRE_ASPECT: "Fire Aspect",
            "Prefer Fire Aspect while the target is not burning and has no fire resistance",
            Toggle { on: true } if SWAP_SWORD;
        LOOTING: "Looting",
            "Prefer Looting on mobs, more so on one that is low or burning. Fire Aspect still comes first",
            Toggle { on: true } if SWAP_SWORD;
        SHARPNESS: "Sharpness",
            "Prefer Sharpness against anything",
            Toggle { on: true } if SWAP_SWORD;
        SMITE: "Smite",
            "Prefer Smite against undead mobs",
            Toggle { on: true } if SWAP_SWORD;
        BANE_OF_ARTHROPODS: "Bane of Arthropods",
            "Prefer Bane of Arthropods against arthropods",
            Toggle { on: true } if SWAP_SWORD;
        SWEEPING_EDGE: "Sweeping Edge",
            "Prefer Sweeping Edge for the sweep's damage",
            Toggle { on: true } if SWAP_SWORD;
        REGULAR_MACE: "Regular mace",
            "Swap to any mace while falling when nothing scores higher",
            Toggle { on: true } if SWAP_MACE;
        DENSITY: "Density",
            "Prefer a Density mace while falling, more the further you fall",
            Toggle { on: true } if SWAP_MACE;
        BREACH: "Breach",
            "Prefer a Breach mace against armour, more the more armour",
            Toggle { on: true } if SWAP_MACE;
        WIND_BURST: "Wind Burst",
            "Prefer a Wind Burst mace while falling, to be thrown back up by the hit",
            Toggle { on: true } if SWAP_MACE;
        IMPALING: "Impaling",
            "Prefer Impaling against aquatic mobs",
            Toggle { on: true } if SWAP_OTHER;
        LUNGE: "Lunge",
            "On a swing at nothing, swap to a Lunge spear to travel",
            Toggle { on: true } if SWAP_SPEAR;
        SPEAR_HITBOX: "Spear hitbox",
            "On a swing at a target past melee reach, swap to a spear for its longer reach",
            Toggle { on: true } if SWAP_SPEAR;
        EXCLUDE_LUNGE: "Exclude Lunge",
            "Leave Lunge spears out of Spear hitbox",
            Toggle { on: true } if SWAP_SPEAR_HITBOX;
        ONLY_ON_WEAPON: "Only on weapon",
            "Only swap while holding an item type picked in Weapons",
            Toggle { on: false };
        WEAPONS: "Weapons",
            "Which item types count for Only on weapon; any material of a picked type counts",
            List { list: &super::kill_aura::SWAP_WEAPONS } if SWAP_WEAPONS;
    }

    Hitboxes / hitboxes: Combat, Normal,
        "Grows the hitboxes your crosshair picks, by an amount rolled fresh for every attack" {
        ENTITIES: "Entities",
            "Which entity kinds get the wider hitbox",
            List { list: &super::entities::HITBOXES };
        EXPAND: "Expand",
            "Blocks added to each side of the hitbox, rolled inside this range on every attack",
            Range { min: 0.0, max: 1.0, low: 0.05, high: 0.15, decimals: 2, log: false };
        CHANCE: "Chance",
            "Percent of attacks that get the wider hitbox; the rest pick the plain one",
            Slider { min: 0.0, max: 100.0, value: 100.0, decimals: 0 };
        IGNORE_FRIENDS: "Ignore friends",
            "Leave friends' hitboxes alone",
            Toggle { on: true };
        ONLY_ON_WEAPON: "Only on weapon",
            "Only widen hitboxes while holding an item type picked in Weapons",
            Toggle { on: false };
        WEAPONS: "Weapons",
            "Which item types count for Only on weapon; any material of a picked type counts",
            List { list: &super::kill_aura::HITBOX_WEAPONS } if HITBOX_WEAPONS;
        SHOW: "Show",
            "Outline the widened hitbox your crosshair picks against",
            Toggle { on: false };
    }

    SprintReset / sprint_reset: Combat, Normal,
        "After each hit, lets go of forward so your next hit knocks back further, and walks you back into range" {
        SPRINT_RESET: "Sprint reset",
            "W-tap: let go of forward after a sprinting hit so the sprint restarts and the next hit gets sprint knockback. AutoWTap replaces it when on",
            Toggle { on: true };
        RELEASE_TICKS: "Release ticks",
            "Ticks forward stays let go after the hit",
            Slider { min: 1.0, max: 5.0, value: 1.0, decimals: 0 } if Show::On(offset_of(sprint_reset::SPRINT_RESET.0));
        CLOSE_IN: "Close in",
            "Hold forward toward the last target you hit while it is out of range. Spacing replaces it when on",
            Toggle { on: true };
        CLOSE_RANGE: "Close in past",
            "Blocks from your eye to the target's hitbox past which you walk in",
            Slider { min: 1.0, max: 4.5, value: 2.8, decimals: 1 } if Show::On(offset_of(sprint_reset::CLOSE_IN.0));
        MAX_ANGLE: "Max angle",
            "Only walk in while the target is within this many degrees of your look",
            Slider { min: 5.0, max: 90.0, value: 40.0, decimals: 0 } if Show::On(offset_of(sprint_reset::CLOSE_IN.0));
        FOLLOW_TIME: "Follow time",
            "Seconds after your last hit that Close in keeps going",
            Slider { min: 0.5, max: 10.0, value: 3.0, decimals: 1 } if Show::On(offset_of(sprint_reset::CLOSE_IN.0));
    }

    AutoWTap / auto_w_tap: Combat, Normal,
        "Lets go of forward for a moment after every sprinting hit, yours or a module's, so the next one knocks back further" {
        MODE: "Mode",
            "W-tap lets go of forward. S-tap presses back as well, which stops you sooner and gives up ground",
            Enum<TapMode> { default: TapMode::WTap };
        RELEASE_TICKS: "Release ticks",
            "Ticks of 50 ms the tap lasts, rolled fresh for every hit",
            Range { min: 1.0, max: 6.0, low: 1.0, high: 2.0, decimals: 0, log: false };
        CHANCE: "Chance",
            "Percent of sprinting hits that are tapped",
            Slider { min: 0.0, max: 100.0, value: 100.0, decimals: 0 };
    }

    AutoDodge / auto_dodge: Combat, Normal,
        "Takes over your walk keys to get you out of minecarts, crystals, anchors, arrows and mace dives, and hands them back after" {
        CARTS: "Minecarts",
            "Dodge TNT minecarts",
            Toggle { on: true };
        CRYSTALS: "Crystals",
            "Dodge end crystals an enemy can reach",
            Toggle { on: true };
        ANCHORS: "Anchors",
            "Dodge respawn anchors an enemy can reach",
            Toggle { on: true };
        ARROWS: "Arrows",
            "Step out of the way of arrows and tridents that would hit you",
            Toggle { on: true };
        DIVES: "Mace dives",
            "Walk out from under an enemy falling on you with a mace",
            Toggle { on: true };
        MIN_DAMAGE: "Min damage",
            "Damage after your armor a blast must be expected to deal before you dodge. Arrows that would hit always count",
            Slider { min: 1.0, max: 20.0, value: 4.0, decimals: 1 };
        OWN: "Own blasts",
            "Dodge what you or your modules set up too. Off leaves those to each module's Max self damage",
            Toggle { on: false };
        JUMP: "Jump",
            "Allow jumps while dodging",
            Toggle { on: true };
        BREAK_CARTS: "Break minecarts",
            "Turn to an enemy's TNT minecart in reach and hit it with the charged weapon in your hand, which breaks one standing still",
            Toggle { on: true };
        TURN: "Turn speed",
            "Degrees per second the sent look may travel to the minecart, rolled fresh inside this range for every one",
            Range { min: 90.0, max: 1800.0, low: 600.0, high: 1000.0, decimals: 0, log: false } if Show::On(offset_of(auto_dodge::BREAK_CARTS.0));
        FEEDBACK: "Feedback",
            "Say over the hotbar when it dodges or breaks a minecart",
            Toggle { on: true };
    }

    Spacing / spacing: Combat, Normal,
        "Walks for you in a fight: stays at the edge of your reach, strafes, and backs off to eat or refill a totem" {
        DISTANCE: "Distance",
            "Blocks from your eye to the target's hitbox to stay at",
            Slider { min: 1.0, max: 6.0, value: 2.8, decimals: 1 };
        WITH_FORWARD: "Only with forward",
            "Only walk for you while you hold the forward key. A side or back key you hold always wins",
            Toggle { on: true };
        STRAFE: "Strafe",
            "Circle the target, changing sides at random and at ledges and walls",
            Toggle { on: true };
        STRAFE_TIME: "Strafe time",
            "Milliseconds before a new side is picked, rolled fresh inside this range every time",
            Range { min: 100.0, max: 4000.0, low: 400.0, high: 1300.0, decimals: 0, log: false } if Show::On(offset_of(spacing::STRAFE.0));
        EATING: "Back off to eat",
            "Walk away from the target while you eat or drink",
            Toggle { on: true };
        TOTEM: "Back off after a totem",
            "Walk away for a second after the totem in your offhand is used up",
            Toggle { on: true };
        LOW_HEALTH: "Back off at health",
            "Walk away at or under this much health, 2 to a heart. 0 turns it off",
            Slider { min: 0.0, max: 20.0, value: 6.0, decimals: 0 };
        FOLLOW_TIME: "Follow time",
            "Seconds after your last hit that the target is still the one to keep away from",
            Slider { min: 1.0, max: 20.0, value: 5.0, decimals: 1 };
        READ: "Read opponent",
            "Against players, step in while their swing is spent and out while yours is, and mind other enemies close by. Off keeps to Distance alone",
            Toggle { on: true };
        CAUTION: "Caution",
            "How much a hit you take counts against one you land. 0 trades freely, 100 steps in only on a spent swing",
            Slider { min: 0.0, max: 100.0, value: 50.0, decimals: 0 } if Show::On(offset_of(spacing::READ.0));
    }

    AutoShield / auto_shield: Combat, Normal,
        "Raises your shield for a blast, an arrow or a mace dive about to hit you. With AutoDodge on, only for what it cannot walk you out of" {
        BLASTS: "Blasts",
            "Raise it for TNT minecarts, end crystals and respawn anchors an enemy can set off",
            Toggle { on: true };
        ARROWS: "Arrows",
            "Raise it for arrows and tridents that would hit you. Piercing goes through a shield",
            Toggle { on: true };
        DIVES: "Mace dives",
            "Raise it just before an enemy falling on you with a mace lands the hit. An axe can still take the shield down first",
            Toggle { on: true };
        MIN_DAMAGE: "Min damage",
            "Damage after your armor worth raising it for",
            Slider { min: 0.0, max: 20.0, value: 4.0, decimals: 1 };
        HOTBAR: "Use hotbar",
            "Switch to a shield in your hotbar when there is none in your offhand",
            Toggle { on: true };
        FACE: "Turn to it",
            "Turn the look sent to the server toward what is coming, since a shield only covers your front",
            Toggle { on: true };
        TURN: "Turn speed",
            "Degrees per second the sent look may travel, rolled fresh inside this range every time",
            Range { min: 90.0, max: 1800.0, low: 600.0, high: 1000.0, decimals: 0, log: false } if Show::On(offset_of(auto_shield::FACE.0));
    }

    AutoPotion / auto_potion: Combat, Normal,
        "Throws splash potions at your feet, or drinks normal ones: Healing and Regeneration on low health, Fire Resistance while you burn, Strength and Speed in a fight" {
        HEALING: "Healing",
            "Use potions of Healing when your health is low",
            Toggle { on: true };
        HEALTH: "Health",
            "Use Healing at or under this much health, 2 to a heart",
            Slider { min: 1.0, max: 19.0, value: 10.0, decimals: 0 } if Show::On(offset_of(auto_potion::HEALING.0));
        FIRE: "Fire Resistance",
            "Use potions of Fire Resistance when you are on fire or in lava without the effect",
            Toggle { on: true };
        REGEN: "Regeneration",
            "Use potions of Regeneration when your health is low and the effect is not active",
            Toggle { on: true };
        REGEN_HEALTH: "Regeneration health",
            "Use Regeneration at or under this much health, 2 to a heart",
            Slider { min: 1.0, max: 19.0, value: 14.0, decimals: 0 } if Show::On(offset_of(auto_potion::REGEN.0));
        STRENGTH: "Strength",
            "Use potions of Strength with an enemy player close",
            Toggle { on: true };
        SPEED: "Speed",
            "Use potions of Swiftness with an enemy player close",
            Toggle { on: true };
        RENEW: "Renew at",
            "Seconds of Strength or Speed left when the next one is used",
            Slider { min: 1.0, max: 30.0, value: 5.0, decimals: 0 };
        ENEMY_RANGE: "Enemy range",
            "Blocks within which an enemy player counts as close, for Strength and Speed",
            Slider { min: 4.0, max: 64.0, value: 24.0, decimals: 0 };
        DRINK: "Drink",
            "Also drink normal potions, which takes 1.6 seconds and slows you. A splash potion of the same effect goes first",
            Toggle { on: true };
        DRINK_RANGE: "Drink range",
            "Never start a drink with an enemy player within this many blocks",
            Slider { min: 4.0, max: 32.0, value: 12.0, decimals: 0 } if Show::On(offset_of(auto_potion::DRINK.0));
        REFILL: "Refill",
            "Bring potions from your inventory to an empty hotbar slot while your inventory is open",
            Toggle { on: true };
        ILLEGIT: "Illegit",
            "Refill with no screen open too, instead of only the moves a hand can make. You stop walking for a moment each time",
            Toggle { on: false } if AUTO_POTION_REFILL;
        SLOT: "Refill slot",
            "Hotbar slot the potions go to, only while it is empty. Auto takes the slot the last one came from, else the first empty one",
            Enum<HotbarSlot> { default: HotbarSlot::Auto } if AUTO_POTION_REFILL;
        KEEP: "Keep",
            "Refill while the hotbar holds fewer potions than this",
            Slider { min: 1.0, max: 9.0, value: 3.0, decimals: 0 } if AUTO_POTION_REFILL;
        REFILL_DELAY: "Refill delay",
            "Milliseconds between two refills, rolled fresh inside this range. Never less than your ping",
            Range { min: 0.0, max: 1000.0, low: 100.0, high: 200.0, decimals: 0, log: false } if AUTO_POTION_REFILL;
        ROTATE: "Rotate",
            "Legit turns your camera down. Silent turns only the look sent to the server. Snap sends a look straight down at once",
            Enum<ThrowRotate> { default: ThrowRotate::Silent };
        TURN: "Turn speed",
            "Degrees per second the aim may travel, rolled fresh inside this range for every throw",
            Range { min: 90.0, max: 1800.0, low: 700.0, high: 1100.0, decimals: 0, log: false } if AUTO_POTION_TURN;
        SWITCH: "Switch delay",
            "Milliseconds between switching to the potion and using it, rolled fresh inside this range",
            Range { min: 0.0, max: 500.0, low: 0.0, high: 50.0, decimals: 0, log: false };
        DELAY: "Throw delay",
            "Milliseconds between two potions, rolled fresh inside this range. Under your ping it throws the next before the last one shows",
            Range { min: 50.0, max: 2000.0, low: 400.0, high: 600.0, decimals: 0, log: false };
        FEEDBACK: "Feedback",
            "Say over the hotbar what it used, and when you have no Healing left",
            Toggle { on: true };
    }

    Reach / reach: Combat, Blatant,
        "Adds to your block and entity reach, by an amount rolled fresh for every attack" {
        ENTITY: "Entity reach",
            "Blocks added to your entity reach, rolled inside this range on every attack",
            Range { min: 0.0, max: 3.0, low: 0.1, high: 0.3, decimals: 2, log: false };
        BLOCK: "Block reach",
            "Blocks added to your block reach, rolled inside this range on every attack or mining click",
            Range { min: 0.0, max: 3.0, low: 0.0, high: 0.5, decimals: 2, log: false };
        CHANCE: "Chance",
            "Percent of attacks that get the extra reach; the rest use the plain reach",
            Slider { min: 0.0, max: 100.0, value: 100.0, decimals: 0 };
        VANILLA_CAP: "Vanilla cap",
            "Keep the extra reach inside what a vanilla server accepts: 3 blocks for entities, less Hitboxes' share, and 1 for blocks",
            Toggle { on: true };
    }

    AutoTotem / auto_totem: Combat, Normal,
        "Keeps a Totem of Undying in your offhand, always or when the next hit could kill" {
        MODE: "Mode",
            "Always refills the offhand whenever it has no totem. Smart waits until one of the checks below fires",
            Enum<TotemMode> { default: TotemMode::Always };
        HEALTH: "Health",
            "Equip at or under this much health, absorption included. 2 is one heart",
            Slider { min: 0.0, max: 36.0, value: 10.0, decimals: 0 } if TOTEM_CHECKS;
        ELYTRA: "Elytra",
            "Equip while gliding",
            Toggle { on: true } if TOTEM_CHECKS;
        FALL: "Fall",
            "Equip when the landing below would deal at least your health in fall damage",
            Toggle { on: true } if TOTEM_CHECKS;
        EXPLOSION: "Explosion",
            "Equip when crystals, lit TNT and swelling creepers in range could deal at least your health",
            Toggle { on: true } if TOTEM_CHECKS;
        DIVE: "Mace dive",
            "Equip when an enemy falling on you with a mace could deal at least your health, unless AutoShield will block it with the shield in your offhand",
            Toggle { on: true } if TOTEM_CHECKS;
        MAINHAND: "Mainhand backup",
            "With a slot screen open, the offhand already holding a totem and a check above firing, swap a second totem into the held hotbar slot. Once the screen is shut and the offhand has used its totem, F moves this one across",
            Toggle { on: false };
        ILLEGIT: "Illegit",
            "Click the totem straight into the offhand under any screen or none, whatever the cursor holds, instead of only the moves a hand can make",
            Toggle { on: true };
        INSTANT_REFILL: "Instant refill",
            "Put the next totem in as soon as the server says one saved you, before it empties the offhand slot. Delay still counts, and Smart's checks are skipped",
            Toggle { on: false };
        DELAY: "Delay",
            "Milliseconds after a move before the next one, rolled fresh inside this range",
            Range { min: 0.0, max: 500.0, low: 0.0, high: 100.0, decimals: 0, log: false };
    }

    AutoArmor / auto_armor: Combat, Normal,
        "Wears the best armour in your inventory, one piece per move" {
        PROTECTION: "Protection",
            "The protection enchantment weighed three times in the score",
            Enum<ArmorProtection> { default: ArmorProtection::Protection };
        BLAST_LEGGINGS: "Blast leggings",
            "Weigh Blast Protection on leggings whatever Protection says",
            Toggle { on: true };
        AVOID_BINDING: "Avoid binding",
            "Never put on a piece with Curse of Binding, and rank a worn one lower",
            Toggle { on: true };
        AVOID_FROST_WALKER: "Avoid frost walker",
            "Never put on boots with Frost Walker, and rank worn ones lower",
            Toggle { on: true };
        ANTI_BREAK: "Anti break",
            "Skip pieces about to break, and take a worn one off when nothing replaces it",
            Toggle { on: false };
        BREAK_AT: "Break at",
            "Uses left at or under which a piece counts as about to break",
            Slider { min: 1.0, max: 100.0, value: 10.0, decimals: 0 } if AUTO_ARMOR_BREAK;
        KEEP_ELYTRA: "Keep elytra",
            "Never replace a worn elytra with a chestplate",
            Toggle { on: true };
        HOTBAR: "Hotbar",
            "With no screen open and the crosshair on nothing, right-click a better piece from the hotbar",
            Toggle { on: true } if AUTO_ARMOR_LEGIT;
        INVENTORY: "Inventory",
            "With your inventory open and the cursor empty, shift-click or number-key a better piece on",
            Toggle { on: true } if AUTO_ARMOR_LEGIT;
        ILLEGIT: "Illegit",
            "Click armour on in your own inventory under any screen but a container's, or none, instead of only the moves a hand can make",
            Toggle { on: false };
        DELAY: "Delay",
            "Milliseconds after a move before the next one, rolled fresh inside this range",
            Range { min: 0.0, max: 1000.0, low: 150.0, high: 300.0, decimals: 0, log: false };
    }

    CrystalAura / crystal_aura: Combat, Blatant,
        "Places end crystals where they hurt a target most and breaks them" {
        TARGETS: "Targets",
            "Which entity kinds may be targeted, shared with TriggerBot and AimAssist",
            List { list: &super::entities::LIST };
        STRICT: "Strict",
            "Only clicks a hand could make: every look the server may check is on the block or crystal, survival reach, nothing through walls, Silent's slot kept a tick. Off lifts all four",
            Toggle { on: true };
        TARGET_RANGE: "Target range",
            "Blocks from you a target may stand",
            Slider { min: 2.0, max: 16.0, value: 10.0, decimals: 0 };
        MIN_DAMAGE: "Min damage",
            "Least a crystal must deal the target, where 2 is one heart",
            Slider { min: 0.0, max: 36.0, value: 6.0, decimals: 1 };
        MAX_SELF: "Max self damage",
            "Most a crystal may deal you",
            Slider { min: 0.0, max: 36.0, value: 6.0, decimals: 1 };
        ANTI_SUICIDE: "Anti suicide",
            "Never place or break a crystal that would take all your health, absorption included",
            Toggle { on: true };
        PLACE: "Place",
            "Place crystals on obsidian and bedrock",
            Toggle { on: true };
        PLACE_DELAY: "Place delay",
            "Milliseconds between placements, rolled fresh inside this range",
            Range { min: 0.0, max: 1000.0, low: 100.0, high: 150.0, decimals: 0, log: false } if Show::On(offset_of(crystal_aura::PLACE.0));
        PLACE_RANGE: "Place range",
            "Blocks from your eye to the clicked block. Strict holds it to 4.5, survival block reach",
            Slider { min: 1.0, max: 6.0, value: 4.5, decimals: 1 } if Show::On(offset_of(crystal_aura::PLACE.0));
        OBSIDIAN: "Place obsidian",
            "With no base in reach that hurts a target enough, place obsidian from the hotbar for the next crystal",
            Toggle { on: true } if Show::On(offset_of(crystal_aura::PLACE.0));
        BREAK: "Break",
            "Hit crystals that hurt a target enough",
            Toggle { on: true };
        BREAK_DELAY: "Break delay",
            "Milliseconds between hits, rolled fresh inside this range",
            Range { min: 0.0, max: 1000.0, low: 50.0, high: 100.0, decimals: 0, log: false } if Show::On(offset_of(crystal_aura::BREAK.0));
        BREAK_RANGE: "Break range",
            "Blocks from your eye to the crystal's hitbox. Strict holds it to 3, survival attack reach",
            Slider { min: 1.0, max: 6.0, value: 3.0, decimals: 1 } if Show::On(offset_of(crystal_aura::BREAK.0));
        FAST_BREAK: "Fast break",
            "Hit a crystal you placed as soon as it appears, without waiting out Break delay. Off by default: no hand reacts in the tick a crystal spawns",
            Toggle { on: false } if Show::On(offset_of(crystal_aura::BREAK.0));
        REPLACE: "Replace",
            "When a base whose crystal was just hit takes the next one. Legit waits for the server to remove the hit crystal. Fast places the tick after the hit. Same tick places in the hit's own tick, which no hand does, so anticheats such as Grim may flag it",
            Enum<CrystalReplace> { default: CrystalReplace::Fast } if Show::On(offset_of(crystal_aura::BREAK.0));
        HIDE: "Hide hit crystals",
            "Hide a crystal the moment you hit it until the server answers, so your crosshair goes through it to the block under it. It comes back if the hit did not count",
            Toggle { on: true } if CRYSTAL_AURA_HIDE;
        ATTEMPTS: "Break attempts",
            "Hits on one crystal before giving up on it",
            Slider { min: 1.0, max: 5.0, value: 2.0, decimals: 0 } if Show::On(offset_of(crystal_aura::BREAK.0));
        FACE_PLACE: "Face place",
            "Drop Min damage to 1.5 against a target at or under Face health, or wearing a nearly broken piece. A crystal under Min damage must deal it as much as it deals you, or kill it",
            Toggle { on: true };
        FACE_HEALTH: "Face health",
            "Target health, absorption included, at or under which Face place starts",
            Slider { min: 1.0, max: 36.0, value: 8.0, decimals: 0 } if Show::On(offset_of(crystal_aura::FACE_PLACE.0));
        FACE_DURABILITY: "Face durability",
            "Percent durability left on any worn piece at or under which Face place starts",
            Slider { min: 0.0, max: 100.0, value: 2.0, decimals: 0 } if Show::On(offset_of(crystal_aura::FACE_PLACE.0));
        SWITCH: "Switch",
            "Normal moves to the crystals and stays. Silent goes back afterwards. Off only places while crystals are held",
            Enum<CrystalSwitch> { default: CrystalSwitch::Silent };
        ANTI_WEAKNESS: "Anti weakness",
            "Under Weakness, take a weapon from the hotbar for the hit, since a bare hand deals nothing",
            Toggle { on: true };
        TURN: "Turn speed",
            "Degrees per second the sent look may travel, rolled fresh inside this range for every new spot",
            Range { min: 90.0, max: 1800.0, low: 600.0, high: 1000.0, decimals: 0, log: false };
        MOVE_FIX: "Move fix",
            "While the sent look is off your camera, re-pick the walk keys so you keep heading the same way",
            Toggle { on: true };
        PAUSE_EAT: "Pause while using",
            "Do nothing while you eat, drink or hold any use",
            Toggle { on: true };
        IGNORE_PEACEFUL: "Ignore peaceful",
            "Work on peaceful too, where vanilla explosions do players no damage",
            Toggle { on: true };
        FEEDBACK: "Feedback",
            "Say over the hotbar when there is no target or an item is missing",
            Toggle { on: true };
        RENDER: "Render",
            "Outline the block the next crystal goes on",
            Toggle { on: true };
    }

    AutoAnchor / auto_anchor: Combat, Blatant,
        "Places respawn anchors near a target, charges them with glowstone and sets them off. Does nothing in the Nether" {
        TARGETS: "Targets",
            "Which entity kinds may be targeted, shared with TriggerBot and AimAssist",
            List { list: &super::entities::LIST };
        TARGET_RANGE: "Target range",
            "Blocks from you a target may stand",
            Slider { min: 2.0, max: 16.0, value: 10.0, decimals: 0 };
        MIN_DAMAGE: "Min damage",
            "Least an anchor must deal the target, where 2 is one heart",
            Slider { min: 0.0, max: 36.0, value: 7.0, decimals: 1 };
        MAX_SELF: "Max self damage",
            "Most an anchor may deal you",
            Slider { min: 0.0, max: 36.0, value: 7.0, decimals: 1 };
        ANTI_SUICIDE: "Anti suicide",
            "Never place or set off an anchor that would take all your health, absorption included",
            Toggle { on: true };
        PLACE_DELAY: "Place delay",
            "Milliseconds between placements, rolled fresh inside this range",
            Range { min: 0.0, max: 1000.0, low: 100.0, high: 150.0, decimals: 0, log: false };
        CHARGE_DELAY: "Charge delay",
            "Milliseconds from a placement to the glowstone, rolled fresh inside this range",
            Range { min: 0.0, max: 1000.0, low: 0.0, high: 50.0, decimals: 0, log: false };
        DETONATE_DELAY: "Detonate delay",
            "Milliseconds from the glowstone to setting the anchor off, rolled fresh inside this range",
            Range { min: 0.0, max: 1000.0, low: 0.0, high: 50.0, decimals: 0, log: false };
        HIDE: "Hide blown anchors",
            "Take an anchor away the moment it is set off, without waiting for the server, so the next one can go in its place. With ping, anticheats such as Grim refuse that next one's clicks and flag them. It comes back if the server refused",
            Toggle { on: false };
        TURN: "Turn speed",
            "Degrees per second the sent look may travel, rolled fresh inside this range for every anchor",
            Range { min: 90.0, max: 1800.0, low: 600.0, high: 1000.0, decimals: 0, log: false };
        MOVE_FIX: "Move fix",
            "While the sent look is off your camera, re-pick the walk keys so you keep heading the same way",
            Toggle { on: true };
        SWAP_BACK: "Swap back",
            "Go back to the item you were holding once there is nothing to click",
            Toggle { on: true };
        IGNORE_PEACEFUL: "Ignore peaceful",
            "Work on peaceful too, where vanilla explosions do players no damage",
            Toggle { on: true };
        FEEDBACK: "Feedback",
            "Say over the hotbar when there is no target or an item is missing",
            Toggle { on: true };
        RENDER: "Render",
            "Outline the anchor, or the cell the next one goes in",
            Toggle { on: true };
    }

    AutoCart / auto_cart: Combat, Blatant,
        "Puts a TNT minecart on a rail by a target and shoots it with a crossbow or a bow. Needs rails, TNT minecarts and the weapon in your hotbar, and flint and steel unless the bow has Flame" {
        WEAPON: "Weapon",
            "What sets the minecart off. A crossbow, or a bow without Flame, shoots through a fire lit with flint and steel from your hotbar. Auto takes a loaded crossbow, else a Flame bow, else any bow",
            Enum<CartWeapon> { default: CartWeapon::Auto };
        RELOAD: "Auto reload",
            "Load an empty crossbow while a target is within Shot range, which slows your walking. Off leaves loading to you: hold right click with the crossbow",
            Toggle { on: true };
        DELAY: "Delay",
            "Milliseconds between clicks, rolled fresh inside this range",
            Range { min: 0.0, max: 1000.0, low: 100.0, high: 150.0, decimals: 0, log: false };
        TARGETS: "Targets",
            "Which entity kinds may be targeted, shared with TriggerBot and AimAssist",
            List { list: &super::entities::LIST };
        TARGET_RANGE: "Target range",
            "Blocks from you a target may stand",
            Slider { min: 2.0, max: 8.0, value: 6.0, decimals: 0 };
        SHOT_RANGE: "Shot range",
            "Blocks from you a TNT minecart may be shot at, whoever placed it. Only the blast's damage to a target counts here, not Target range",
            Slider { min: 4.0, max: 32.0, value: 20.0, decimals: 0 };
        MIN_DAMAGE: "Min damage",
            "Least the minecart must deal the target, worked out at its weakest blast",
            Slider { min: 0.0, max: 36.0, value: 7.0, decimals: 1 };
        MAX_SELF: "Max self damage",
            "Most the minecart may deal you, worked out at its strongest blast",
            Slider { min: 0.0, max: 36.0, value: 7.0, decimals: 1 };
        ANTI_SUICIDE: "Anti suicide",
            "Never place or shoot a minecart that could take all your health, absorption included",
            Toggle { on: true };
        TURN: "Turn speed",
            "Degrees per second the sent look may travel, rolled fresh inside this range for every spot",
            Range { min: 90.0, max: 1800.0, low: 600.0, high: 1000.0, decimals: 0, log: false };
        CAMERA: "Turn camera",
            "Turn your camera to the rail, the fire, the minecart and the shot, so you see every turn. Off turns only the look sent to the server",
            Toggle { on: true };
        MOVE_FIX: "Move fix",
            "While the sent look is off your camera, re-pick the walk keys so you keep heading the same way",
            Toggle { on: true };
        SWAP_BACK: "Swap back",
            "Go back to the item you were holding once there is nothing to click",
            Toggle { on: true };
        REFILL: "Refill carts",
            "While a target is in range and your hotbar has no TNT minecart, move one from your inventory into an empty hotbar slot. Lets go of your walk keys for a moment first, since servers undo the move while you walk",
            Toggle { on: true };
        IMPRISON: "Imprison first",
            "With AutoWeb on, wait for its webs on the target before the rail goes down. With AutoWeb's Rotate on Legit, this turns your camera too",
            Toggle { on: true };
        PREDICT: "Predict movement",
            "Put the rail where a moving target will be when the minecart goes off, worked out from its speed and the ground around it over the time the turn, the clicks, the draw, the arrow and your ping take. A target in a web is taken to stay. Off puts the rail by the target as it stands",
            Toggle { on: true };
        SHIELD: "Shield block",
            "Before the minecart goes off, put a block from your hotbar between you and it when that takes a heart or more off your damage. Obsidian first, then crying obsidian, cobblestone, cobbled deepslate, stone, deepslate, netherrack, end stone or dirt. Max self damage counts the block as placed",
            Toggle { on: true };
        IGNORE_PEACEFUL: "Ignore peaceful",
            "Work on peaceful too, where vanilla explosions do players no damage",
            Toggle { on: true };
        FEEDBACK: "Feedback",
            "Say over the hotbar what it is doing, or why it is not",
            Toggle { on: true };
        RENDER: "Render",
            "Outline the rail or the minecart",
            Toggle { on: true };
    }

    AutoWeb / auto_web: Combat, Normal,
        "Places cobwebs from your hotbar on a target. At its defaults every web is one your own crosshair could place" {
        TARGETS: "Targets",
            "Which entity kinds may be targeted, shared with TriggerBot and AimAssist",
            List { list: &super::entities::LIST };
        SHAPE: "Shape",
            "Feet or Head places one web there. Double imprison places the feet web, then one at the head on top of it",
            Enum<WebShape> { default: WebShape::Double };
        ABOVE: "Layers above",
            "Extra webs stacked over the top one",
            Slider { min: 0.0, max: 2.0, value: 0.0, decimals: 0 };
        AROUND: "Layers around",
            "Rings of webs around the target, at each height Shape fills",
            Slider { min: 0.0, max: 2.0, value: 0.0, decimals: 0 };
        COVER: "Cover all",
            "When the target stands over a block edge, web every block it touches. Off places one, which already slows it",
            Toggle { on: false };
        PRIORITY: "Priority",
            "Which target in range is webbed first",
            Enum<Priority> { default: Priority::ClosestAngle };
        TARGET_RANGE: "Target range",
            "Blocks from your eye to the target's hitbox",
            Slider { min: 1.0, max: 8.0, value: 4.5, decimals: 1 };
        FOV: "FOV",
            "Only targets inside this many degrees around your crosshair. 360 is everywhere",
            Slider { min: 10.0, max: 360.0, value: 100.0, decimals: 0 };
        GROUND: "Only on ground",
            "Wait until the target stands on something or is already in a web. Off also places where a jumping target will land",
            Toggle { on: false };
        LEAD: "Extra lead",
            "Ticks added to how far a moving target is led, which your ping, turn and delays already set. Raise it if webs land behind the target, lower it if they land too far ahead",
            Slider { min: -5.0, max: 10.0, value: 0.0, decimals: 0 };
        AVOID_SELF: "Avoid self",
            "Never place a web that touches you",
            Toggle { on: true };
        ROTATE: "Rotate",
            "Legit turns your camera. Silent turns only the look sent to the server. Snap sends the look and the click at once",
            Enum<ThrowRotate> { default: ThrowRotate::Legit };
        TURN: "Turn speed",
            "Degrees per second the aim may travel, rolled fresh inside this range for every web",
            Range { min: 90.0, max: 1800.0, low: 300.0, high: 500.0, decimals: 0, log: false } if AUTO_WEB_TURN;
        MOVE_FIX: "Move fix",
            "While the sent look is off your camera, re-pick the walk keys so you keep heading the same way",
            Toggle { on: true } if AUTO_WEB_SILENT;
        RANGE: "Place range",
            "Blocks from your eye to the face clicked. Legit and Silent hold it to 4.5, survival reach",
            Slider { min: 1.0, max: 5.5, value: 4.5, decimals: 1 };
        WALLS: "Through walls",
            "Click faces you cannot see",
            Toggle { on: false } if AUTO_WEB_SNAP;
        PER_TICK: "Webs per tick",
            "Most webs placed in one tick",
            Slider { min: 1.0, max: 6.0, value: 1.0, decimals: 0 } if AUTO_WEB_SNAP;
        REACTION: "Reaction",
            "Milliseconds between picking a new target and starting on it, rolled fresh inside this range",
            Range { min: 0.0, max: 1000.0, low: 100.0, high: 200.0, decimals: 0, log: false };
        PLACE_DELAY: "Place delay",
            "Milliseconds between webs, rolled fresh inside this range",
            Range { min: 0.0, max: 1000.0, low: 200.0, high: 300.0, decimals: 0, log: false };
        SWITCH: "Switch",
            "Select the cobwebs in your hotbar. Off only places while you hold them",
            Toggle { on: true };
        SWITCH_DELAY: "Switch delay",
            "Milliseconds between selecting the cobwebs and placing one, rolled fresh inside this range",
            Range { min: 0.0, max: 500.0, low: 50.0, high: 100.0, decimals: 0, log: false } if AUTO_WEB_SWITCH;
        SWAP_BACK: "Swap back",
            "Go back to the item you were holding once there is nothing to web",
            Toggle { on: true } if AUTO_WEB_SWITCH;
        FEEDBACK: "Feedback",
            "Say over the hotbar when a target is near and you have no cobwebs",
            Toggle { on: true };
        RENDER: "Render",
            "Outline the block the next web goes in",
            Toggle { on: true };
    }

    Criticals / criticals: Combat, Blatant,
        "Makes your attacks critical hits, and your mace hits smash attacks" {
        MODE: "Mode",
            "Packet and Bypass report a tiny hop just before the hit. Jump and Mini jump really hop and hold the hit until you come down. None leaves hits alone",
            Enum<CritMode> { default: CritMode::Packet };
        ONLY_KILL_AURA: "Only KillAura",
            "Only crit hits on KillAura's current target",
            Toggle { on: false } if CRITICALS_ACTS;
        SMASH: "Smash attack",
            "With a mace in hand, report a fall before every hit so it lands as a smash attack, in any mode",
            Toggle { on: true };
        HEIGHT: "Extra height",
            "Blocks added to the reported fall. More height, more smash damage; too much and the server puts you back",
            Slider { min: 0.0, max: 100.0, value: 0.0, decimals: 1 } if CRITICALS_HOP;
        ONE_HIT: "One hit",
            "Send MaceKill's long reported fall instead, with MaceKill's settings, without turning that module on",
            Toggle { on: false } if CRITICALS_SMASH;
    }

    MaceKill / mace_kill: Combat, Blatant,
        "Makes a mace hit report a long fall for a far bigger smash, and can hit through totems" {
        SERVER: "Server",
            "Vanilla holds Fall height to what the server lets through after the spam packets (22 with 4) and sends one hit. Paper sends Fall height as set and allows Bypass totems",
            Enum<MaceKillServer> { default: MaceKillServer::Vanilla };
        SWING: "Swing arm",
            "Send a swing with each hit",
            Toggle { on: true };
        SKIP_BLOCKED: "Skip blocked",
            "Leave the hit alone when the target is a player blocking with a shield or in creative, so the reported fall is not taken as real",
            Toggle { on: true };
        FALL: "Fall height",
            "Blocks the reported fall is long. Vanilla servers allow 22 with 4 spam packets",
            Slider { min: 1.0, max: 169.0, value: 22.0, decimals: 0 };
        SPARE: "Spam packets",
            "Movement packets sent first so the server allows the long move. Vanilla counts up to 5 a tick: 4 give 22 blocks. Paper allows 10 blocks per packet. Hits through a totem work out their own count",
            Slider { min: 1.0, max: 17.0, value: 4.0, decimals: 0 };
        OFFSET: "Use offset",
            "Come back down a little beside and above where you stood, on a free spot, so a lost packet costs no fall damage",
            Toggle { on: true };
        OFFSET_SIDE: "Side offset",
            "Blocks to the side the landing spot moves",
            Slider { min: 0.0, max: 0.99, value: 0.05, decimals: 2 } if MACE_KILL_OFFSET;
        OFFSET_UP: "Y offset",
            "Blocks above your feet the landing spot sits. Some is needed to land without damage",
            Slider { min: 0.0, max: 0.99, value: 0.01, decimals: 2 } if MACE_KILL_OFFSET;
        TOTEM: "Bypass totems",
            "One more hit in the same tick for each totem the target holds, each from higher up, so a totem only saves them from the hit before",
            Toggle { on: false } if MACE_KILL_PAPER;
        HITS: "Attacks",
            "The most hits sent, the first included",
            Slider { min: 1.0, max: 3.0, value: 3.0, decimals: 0 } if MACE_KILL_TOTEM;
        STEP: "Height increase",
            "The least each follow-up's fall grows by. It is raised further when needed to beat the hit before through the target's armour",
            Slider { min: 1.0, max: 100.0, value: 9.0, decimals: 0 } if MACE_KILL_TOTEM;
    }

    SpearKill / spear_kill: Combat, Blatant,
        "Charges a spear at a target and reports a run-up behind the hit, so it lands at a speed that kills in one" {
        TARGETS: "Targets",
            "Which entity kinds may be charged at, shared with TriggerBot and AimAssist",
            List { list: &super::entities::LIST };
        RANGE: "Range",
            "Blocks from your eye to the target's hitbox. The hit reaches 4.5 blocks plus Run-up",
            Slider { min: 3.0, max: 26.0, value: 12.0, decimals: 1 };
        FOV: "FOV",
            "Width in degrees of the cone around your view a target must be inside, 360 for anywhere",
            Slider { min: 10.0, max: 360.0, value: 360.0, decimals: 0 };
        RUN_UP: "Run-up",
            "Blocks of run-up reported behind each hit. More is more damage and more reach. A wall behind you shortens it",
            Slider { min: 2.0, max: 22.0, value: 9.5, decimals: 1 };
        TURN: "Turn speed",
            "Degrees per second the sent look may turn, rolled fresh inside this range for every target",
            Range { min: 60.0, max: 3600.0, low: 1000.0, high: 1400.0, decimals: 0, log: false };
        AUTO: "Auto charge",
            "Charge the spear when a target is in range. Off, it only helps while you hold right click with one",
            Toggle { on: true };
        SWAP: "Swap to spear",
            "Take a spear from your hotbar for it, and go back to the item you were holding afterwards",
            Toggle { on: true } if Show::On(offset_of(spear_kill::AUTO.0));
        RENDER: "Highlight",
            "Outline the target's hitbox",
            Toggle { on: true };
        FEEDBACK: "Feedback",
            "Say over the hotbar how far the target is, what is stopping the hit, and whether it landed",
            Toggle { on: true };
    }

    GodReach / god_reach: Combat, Blatant,
        "Hits a far target, also behind walls: goes up, across and down to it, hits and comes back, all in one tick" {
        TARGETS: "Targets",
            "Which entity kinds may be hit, shared with TriggerBot and AimAssist",
            List { list: &super::entities::LIST };
        SERVER: "Server",
            "Which movement check to stay under. Vanilla lets a hit reach about 20 blocks. Paper lets it reach over 100",
            Enum<MaceKillServer> { default: MaceKillServer::Vanilla };
        RANGE: "Range",
            "Blocks from your eye to the target's hitbox. Vanilla stops at 22 whatever is set here",
            Slider { min: 4.0, max: 150.0, value: 100.0, decimals: 0 };
        FOV: "FOV",
            "Width in degrees of the cone around your view a target must be inside, 360 for anywhere",
            Slider { min: 5.0, max: 360.0, value: 30.0, decimals: 0 };
        WALLS: "Through walls",
            "Also pick targets you cannot see",
            Toggle { on: true };
        AUTO: "Auto hit",
            "Hit whenever your attack is charged. Off, it hits when you left click",
            Toggle { on: false };
        RENDER: "Highlight",
            "Outline the target a click would hit",
            Toggle { on: true };
        FEEDBACK: "Feedback",
            "Say over the hotbar when a hit was sent, when there is no way to the target, and when the server put you back",
            Toggle { on: true };
    }

    KillAura / kill_aura: Combat, Blatant,
        "Attacks chosen entities around you" {
        TARGETS: "Targets",
            "Which entity kinds may be attacked, shared with TriggerBot and AimAssist",
            List { list: &super::entities::LIST };
        HOLDING: "Attack when holding",
            "Weapons only attacks with an item picked in Weapons. All attacks with anything",
            Enum<AttackItems> { default: AttackItems::Weapons };
        WEAPONS: "Weapons",
            "Which item types count as a weapon; any material of a picked type counts",
            List { list: &super::kill_aura::WEAPONS } if KILL_AURA_WEAPONS;
        ROTATE: "Rotate",
            "Camera turns your view onto the target. Silent turns only the look sent to the server and leaves the camera alone. Snap sends a look straight at the target for the one tick a hit is judged by, then yours again. On look turns nothing and only hits what your crosshair is on",
            Enum<RotateMode> { default: RotateMode::Snap };
        TURN: "Turn speed",
            "Degrees per second the aim may travel, rolled fresh inside this range for every target",
            Range { min: 90.0, max: 1800.0, low: 600.0, high: 1000.0, decimals: 0, log: false } if KILL_AURA_TURN;
        MOVE_FIX: "Move fix",
            "While the sent look is off your camera, re-pick the walk keys so you keep heading the same way",
            Toggle { on: true } if KILL_AURA_SENT;
        AUTO_SWITCH: "Auto switch",
            "Swap to an accepted weapon in the hotbar to attack",
            Toggle { on: false };
        SWAP_BACK: "Swap back",
            "Go back to the slot you were holding when attacking stops",
            Toggle { on: false } if Show::On(offset_of(kill_aura::AUTO_SWITCH.0));
        SHIELD: "Shield mode",
            "A target blocking with a shield: Ignore leaves them alone, Break swaps to an axe to disable the shield (needs Auto switch), None attacks as normal",
            Enum<ShieldMode> { default: ShieldMode::None };
        ONLY_CLICK: "Only on click",
            "Only attack while the attack button is held",
            Toggle { on: false };
        PRIORITY: "Priority",
            "Which target in range is picked first",
            Enum<Priority> { default: Priority::ClosestAngle } if KILL_AURA_PICKS;
        MULTI: "Multi hit",
            "Also hit more targets in the same tick, without turning to them. The server resets the charge on every swing, so only the first hit is full: the rest deal about a fifth of the damage and never crit, and an anticheat sees hits no look aimed at",
            Toggle { on: false } if KILL_AURA_SNAP;
        MAX_TARGETS: "Max targets",
            "Targets hit in one tick, the first included",
            Slider { min: 2.0, max: 5.0, value: 2.0, decimals: 0 } if KILL_AURA_MULTI;
        TELEPORT: "Spam teleport",
            "Keep teleporting around the target, behind their back where there is room. It stands as far out as Range allows, so a Range of 4.5 or more keeps you out of a normal player's reach",
            Toggle { on: false } if KILL_AURA_SNAP;
        TELEPORT_DELAY: "Teleport delay",
            "Ticks between teleports",
            Slider { min: 1.0, max: 20.0, value: 1.0, decimals: 0 } if KILL_AURA_TELEPORT;
        RANGE: "Range",
            "Blocks from your eye to the target's hitbox, where vanilla reach is 3",
            Slider { min: 1.0, max: 6.0, value: 3.0, decimals: 1 };
        WALLS_RANGE: "Walls range",
            "Range for a target you cannot see, 0 for never through walls",
            Slider { min: 0.0, max: 6.0, value: 3.0, decimals: 1 } if KILL_AURA_PICKS;
        PASSIVE_AGE: "Passive age",
            "Which ages of animals and villagers to attack",
            Enum<AgeFilter> { default: AgeFilter::Adult };
        HOSTILE_AGE: "Hostile age",
            "Which ages of zombies, piglins, hoglins and zoglins to attack",
            Enum<AgeFilter> { default: AgeFilter::Both };
        IGNORE_NAMED: "Ignore named",
            "Leave mobs with a custom name alone",
            Toggle { on: false };
        IGNORE_PASSIVE: "Ignore passive",
            "Leave endermen, piglins, zombified piglins and wolves alone until they turn hostile",
            Toggle { on: true };
        IGNORE_TAMED: "Ignore tamed",
            "Leave mobs you tamed alone",
            Toggle { on: false };
        PAUSE_LAG: "Pause on lag",
            "Stop while the server has not ticked for a second",
            Toggle { on: true };
        PAUSE_USE: "Pause on use",
            "Stop while you eat, drink, block or mine",
            Toggle { on: false };
        PAUSE_CA: "Pause on CrystalAura",
            "Stop while CrystalAura is placing or breaking",
            Toggle { on: true };
        TPS_SYNC: "TPS sync",
            "Stretch the delay by the server's measured tick rate",
            Toggle { on: true };
        CUSTOM_DELAY: "Custom delay",
            "Swing on Hit delay instead of waiting for the attack charge",
            Toggle { on: false };
        HIT_DELAY: "Hit delay",
            "Ticks between swings",
            Slider { min: 0.0, max: 60.0, value: 11.0, decimals: 0 } if Show::On(offset_of(kill_aura::CUSTOM_DELAY.0));
        SWITCH_DELAY: "Switch delay",
            "Ticks to wait after a hotbar change before attacking",
            Slider { min: 0.0, max: 10.0, value: 0.0, decimals: 0 };
        RENDER: "Render",
            "Outline the target",
            Toggle { on: true };
    }

    SafeAnchor / safe_anchor: Combat, Normal,
        "After you place a respawn anchor, charges it with one glowstone and puts a glowstone block between you and it" {
        SHIELD: "Shield",
            "After the charge, place a glowstone block in the cell between you and the anchor to take the blast. Skipped when you stand in that cell",
            Toggle { on: true };
        SILENT: "Silent",
            "Turn only the look sent to the server and leave the camera alone. Off turns the camera, so you see each click being aimed",
            Toggle { on: false };
        TURN: "Turn speed",
            "Degrees per second the aim may travel, rolled fresh inside this range for every anchor",
            Range { min: 90.0, max: 1800.0, low: 500.0, high: 800.0, decimals: 0, log: false };
        MOVE_FIX: "Move fix",
            "While the sent look is off your camera, re-pick the walk keys so you keep heading the same way",
            Toggle { on: true } if Show::On(offset_of(safe_anchor::SILENT.0));
        SWAP_BACK: "Swap back",
            "Go back to the item you were holding once the glowstone is used",
            Toggle { on: true };
        HOLD: "Hold to detonate",
            "Let a held right click set off a charged anchor, so you can hold the button instead of clicking. The camera goes back to the anchor after the shield, and to where you placed it after the blast, so a hold keeps going. Off keeps every held click off anchors; only a fresh press detonates",
            Toggle { on: true };
        HIDE: "Hide blown anchors",
            "Take an anchor away the moment you set it off, without waiting for the server, so the next one can go in its place. With ping, anticheats such as Grim refuse that next one's clicks and flag them. It comes back if the server refused",
            Toggle { on: false };
    }

    CrystalMacro / crystal_macro: Combat, Blatant,
        "Hold right click with end crystals to place them on the obsidian or bedrock you look at and break the crystal you look at" {
        PLACE_DELAY: "Place delay",
            "Milliseconds between placements, rolled fresh inside this range. A tick is 50",
            Range { min: 0.0, max: 500.0, low: 0.0, high: 50.0, decimals: 0, log: false };
        REQUIRE_LOOK: "Require look",
            "Only hit a crystal your crosshair is on. Off also hits the crystal on the block you look at by turning the look sent to the server onto it, which your camera does not show. Warning: anticheats that compare your rotations with your camera movement or check for fast turns before hits can flag it",
            Toggle { on: true };
        BREAK_DELAY: "Break delay",
            "Milliseconds between hits, rolled fresh inside this range. A tick is 50",
            Range { min: 0.0, max: 500.0, low: 0.0, high: 50.0, decimals: 0, log: false } if Show::On(offset_of(crystal_macro::REQUIRE_LOOK.0));
        REPLACE: "Replace",
            "When the base under the crystal you just hit takes the next one. Legit waits for the server to remove the hit crystal, a round trip. Fast places the tick after the hit. Same tick places in the hit's own tick, which no hand does, so anticheats such as Grim may flag it",
            Enum<CrystalReplace> { default: CrystalReplace::Fast };
        HIDE: "Hide hit crystals",
            "Hide a crystal the moment you hit it until the server answers, so your crosshair goes through it to the block under it. It comes back if the hit did not count",
            Toggle { on: true } if CRYSTAL_MACRO_HIDE;
        SILENT_DELAY: "Silent delay",
            "Ticks from a crystal appearing to the hit. The hit also waits until the turned look is on the crystal. Lower is faster and easier for an anticheat to flag",
            Slider { min: 0.0, max: 10.0, value: 2.0, decimals: 0 } if Show::Off(offset_of(crystal_macro::REQUIRE_LOOK.0));
        TURN: "Turn speed",
            "Degrees per second the sent look may travel, rolled fresh for every crystal. The turn eases out like a hand, so even a high speed is not a snap",
            Range { min: 90.0, max: 1800.0, low: 900.0, high: 1400.0, decimals: 0, log: false } if Show::Off(offset_of(crystal_macro::REQUIRE_LOOK.0));
    }

    Xray / xray: Render, Legit,
        "Draws chosen blocks through terrain, each in its own colour" {
        BLOCKS: "Blocks",
            "Which blocks are drawn through terrain, and in what colour",
            List { list: &super::esp::blocks::XRAY };
        LAVA: "Show lava",
            "Draw lava in red, whether or not it is switched on in Blocks",
            Toggle { on: true };
        LAVRENDER: "Lavrender",
            "Fade lava out with distance, so lava near you is strong and a far lava sea barely shows. Off draws all lava at the same opacity",
            Toggle { on: true };
        EXPOSED: "Exposed only",
            "Draw only blocks with at least one side open to air, a fluid or a block that is not a full cube",
            Toggle { on: false };
        RANGE: "Range",
            "How far from you in blocks the sweep looks",
            Slider { min: 16.0, max: 256.0, value: 96.0, decimals: 0 };
        SHAPE: "Shape",
            "Lines draws the outline of a shape, Sides fills its faces, Both does each",
            Enum<Shape> { default: Shape::Both };
        FILL: "Fill",
            "How solid the filled faces are, 0 to 255",
            Slider { min: 0.0, max: 255.0, value: 25.0, decimals: 0 };
    }

    BlockEsp / block_esp: Render, Legit,
        "Draws the blocks you pick through terrain; none ship switched on" {
        BLOCKS: "Blocks",
            "Which blocks are drawn through terrain, and in what colour",
            List { list: &super::esp::blocks::BLOCK_ESP };
        RANGE: "Range",
            "How far from you in blocks the sweep looks",
            Slider { min: 16.0, max: 512.0, value: 512.0, decimals: 0 };
        SHAPE: "Shape",
            "Lines draws the outline of a shape, Sides fills its faces, Both does each",
            Enum<Shape> { default: Shape::Both };
        FILL: "Fill",
            "How solid the filled faces are, 0 to 255",
            Slider { min: 0.0, max: 255.0, value: 25.0, decimals: 0 };
    }

    OreEsp / ore_esp: Render, Legit,
        "Draws every ore through terrain, each in its own colour" {
        BLOCKS: "Blocks",
            "Which ores are drawn through terrain, and in what colour",
            List { list: &super::esp::blocks::ORES };
        EXPOSED: "Exposed only",
            "Draw only blocks with at least one side open to air, a fluid or a block that is not a full cube",
            Toggle { on: false };
        RANGE: "Range",
            "How far from you in blocks the sweep looks",
            Slider { min: 16.0, max: 256.0, value: 64.0, decimals: 0 };
        SHAPE: "Shape",
            "Lines draws the outline of a shape, Sides fills its faces, Both does each",
            Enum<Shape> { default: Shape::Both };
        FILL: "Fill",
            "How solid the filled faces are, 0 to 255",
            Slider { min: 0.0, max: 255.0, value: 25.0, decimals: 0 };
    }

    SeedXray / seed_xray: Render, Legit,
        "Works out where the ores are from the world seed, hidden ones included" {
        SEED: "Seed",
            "The world's seed, a number or the text it was made from",
            Text { max_len: 32, default: "", expand: false, hint: "Type a seed" };
        BLOCKS: "Ores",
            "Which ores are drawn, and in what colour",
            List { list: &super::seed_xray::ORES };
        RANGE: "Range",
            "How far from you in blocks ores are worked out and drawn",
            Slider { min: 16.0, max: 256.0, value: 64.0, decimals: 0 };
        SHAPE: "Shape",
            "Lines draws the outline of a shape, Sides fills its faces, Both does each",
            Enum<Shape> { default: Shape::Both };
        FILL: "Fill",
            "How solid the filled faces are, 0 to 255",
            Slider { min: 0.0, max: 255.0, value: 25.0, decimals: 0 };
    }

    SoundEsp / sound_esp: Render, Legit,
        "Searches for sounds that do not occur naturally, to find a base" {
        SOUNDS: "Sounds",
            "Which sounds mark their block, and in what colour",
            List { list: &super::sound_esp::SOUNDS };
        DURATION: "Duration",
            "Seconds a block stays marked after its sound; type a number for longer than the bar",
            Slider { min: 1.0, max: 600.0, value: 60.0, decimals: 0 };
        SHAPE: "Shape",
            "Lines draws the outline of a shape, Sides fills its faces, Both does each",
            Enum<Shape> { default: Shape::Both };
        FILL: "Fill",
            "How solid the filled faces are, 0 to 255",
            Slider { min: 0.0, max: 255.0, value: 25.0, decimals: 0 };
    }

    Basefinder / basefinder: World, Legit,
        "Outlines chunks with signs of players: grown amethyst, grown or cut plants and placed blocks" {
        AMETHYST: "Amethyst",
            "Score geodes whose bud stages are too skewed to be fresh from generation",
            Toggle { on: true };
        KELP: "Grown kelp",
            "Score kelp that has grown past the ages generation gives it",
            Toggle { on: true };
        BROKEN: "Cut plants",
            "Score kelp and nether vines whose tip was broken off",
            Toggle { on: true };
        CANE: "Grown sugar cane",
            "Score sugar cane that has aged since generation; a farm has many, one or two can be a passing player",
            Toggle { on: true };
        PLACED: "Placed blocks",
            "Score blocks no structure generates, like shulker boxes, beacons and lit furnaces",
            Toggle { on: true };
        MIN_BUDS: "Min buds",
            "Amethyst buds a geode needs before its stages are tested",
            Slider { min: 8.0, max: 200.0, value: 20.0, decimals: 0 };
        MIN_SCORE: "Min score",
            "Score out of 100 a chunk needs to be outlined",
            Slider { min: 1.0, max: 100.0, value: 20.0, decimals: 0 };
        RANGE: "Range",
            "How far from you in chunks outlines are drawn",
            Slider { min: 4.0, max: 128.0, value: 32.0, decimals: 0 };
        EVIDENCE: "Show evidence",
            "Also box each block that counted, coloured by signal",
            Toggle { on: true };
    }

    NewChunks / new_chunks: World, Legit,
        "Marks chunks generated as you load them, from liquid that starts flowing next to a source. Only chunks loaded while this is on" {
        SHOW_OLD: "Show old",
            "Also mark chunks that already held flowing liquid when they arrived",
            Toggle { on: true };
        HEIGHT: "Height",
            "Y level the marks are drawn at",
            Slider { min: -64.0, max: 320.0, value: 0.0, decimals: 0 };
        RANGE: "Range",
            "How far from you in chunks marks are drawn",
            Slider { min: 4.0, max: 128.0, value: 32.0, decimals: 0 };
    }

    WorldDownload / world_download: World, Legit,
        "Saves the chunks around you to a .litematic. Chunks still to load are marked orange; it saves and turns off once all are in" if built(feature = "world_download") {
        LOADED: "Loaded area",
            "Save the area the server sends you. Off uses Radius",
            Toggle { on: true };
        RADIUS: "Radius",
            "How far from where you turned it on, in chunks. At most 32 in the browser",
            Slider { min: 1.0, max: 64.0, value: 32.0, decimals: 0 } if WORLD_DOWNLOAD_RADIUS;
    }

    ReplayRecorder / replay_recorder: Misc, Legit,
        "Records each session from the moment you join, to watch from the Replays button the multiplayer screen shows while this is on. Turned on in a world, it starts with the next join" if built(feature = "replay") {
        FORMAT: "Format",
            "ReplayMod: a .mcpr file ReplayMod opens too. Torch: this client's format, which seeks faster and survives a crash",
            Enum<ReplayFormat> { default: ReplayFormat::Torch };
    }

    SeedCracker / seed_cracker: World, Legit,
        "Works out the world seed from structures, End pillars and decorations" {
        FINDERS: "Finders",
            "Which structures and decorations are looked for",
            List { list: &super::seed_cracker::FINDERS };
        BEDROCK: "Bedrock",
            "Also read the bedrock at the bottom and top of the Nether and the bottom of the Overworld",
            Toggle { on: true };
        IGNORE_HASH: "Ignore server hash",
            "For a server whose hashed seed is hidden or fake: do not use it, and read geodes to pick the seed instead",
            Toggle { on: false };
        MODE: "Mode",
            "Fast also lifts from finds that are not key and filters candidates sooner",
            Enum<CrackMode> { default: CrackMode::Fast };
        SHOW_BOXES: "Show boxes",
            "Draw what each finder matched, in its colour",
            Toggle { on: true };
        SEND: "Send to Seed Xray",
            "Put a found seed into Seed Xray's Seed setting",
            Toggle { on: true };
        HELP: "Help",
            "What to look for, and which finds are key",
            Button { text: "Open Help", key: "help" };
        HUD: "HUD",
            "Show progress in a HUD panel instead of chat; the found seed still goes to chat to copy",
            Toggle { on: true };
        SHARE: "Share",
            "Copy this world's finds as text, for a friend to import and search with",
            Button { text: "Copy", key: "share" };
        FRIEND: "Friend's share",
            "Paste a friend's copied finds here, then press Import",
            Text { max_len: 65536, default: "", expand: true, hint: "Paste a share" };
        IMPORT: "Import",
            "Same hashed seed as yours: adds their finds. Another: switches to their world, yours stays cached",
            Button { text: "Import", key: "import" };
    }

    StorageEsp / storage_esp: Render, Legit,
        "Draws chests, shulkers and furnaces through terrain" {
        BLOCKS: "Blocks",
            "Which containers are drawn through terrain, and in what colour",
            List { list: &super::esp::blocks::STORAGE };
        RANGE: "Range",
            "How far from you in blocks the sweep looks",
            Slider { min: 16.0, max: 384.0, value: 384.0, decimals: 0 };
        SHAPE: "Shape",
            "Lines draws the outline of a shape, Sides fills its faces, Both does each",
            Enum<Shape> { default: Shape::Both };
        FILL: "Fill",
            "How solid the filled faces are, 0 to 255",
            Slider { min: 0.0, max: 255.0, value: 50.0, decimals: 0 };
    }

    Esp / esp: Render, Legit,
        "Draws every player's hitbox through terrain, friends in the accent colour, and other entities if picked" {
        SHAPE: "Shape",
            "Lines draws the outline of a shape, Sides fills its faces, Both does each",
            Enum<Shape> { default: Shape::Both };
        FILL: "Fill",
            "How solid the filled faces are, 0 to 255",
            Slider { min: 0.0, max: 255.0, value: 50.0, decimals: 0 };
        TRACERS: "Tracers",
            "Draw a line from the crosshair to each player",
            Toggle { on: false };
        FRIEND_COLOR: "Friend color",
            "Draw friends in the click GUI's accent colour instead of white",
            Toggle { on: true };
        LOCATOR_BAR: "Locator bar",
            "Keep players who are too far to see on the ESP, at the last position the server's locator bar gave",
            Toggle { on: false };
        ENTITIES: "Entities",
            "Also draw mobs and other entities, the ones picked in the list below",
            Toggle { on: false };
        ENTITY_LIST: "Entity list",
            "Which entities are drawn, and in what colour",
            List { list: &super::entities::ESP } if ESP_ENTITIES;
    }

    LogoutSpots / logout_spots: Render, Legit,
        "Marks where other players logged out, with their name and health" {
        FULL_HEIGHT: "Full height",
            "Draw the player's whole box rather than a flat square at their feet",
            Toggle { on: true };
        THROUGH_WALLS: "Through walls",
            "Draw the boxes over terrain",
            Toggle { on: true };
        SCALE: "Scale",
            "Size of the name above each spot",
            Slider { min: 0.5, max: 3.0, value: 1.0, decimals: 1 };
        NOTIFY: "Notify",
            "Say in chat who logged out and where",
            Toggle { on: false };
        PERSIST: "Persist in RAM",
            "Keep spots for every server joined this session, kept through disconnects, dimension changes and turning the module off. Nothing is written to disk",
            Toggle { on: false };
        CLEAR: "Clear",
            "Forget every spot, on every server",
            Button { text: "Clear all", key: "clear" };
    }

    Trajectories / trajectories: Render, Legit,
        "Draws where the bow, crossbow, trident or throwable in your hand would land" {
        ENTITIES: "Stop at entities",
            "End the line at the first player, mob or other entity it would hit, and box it",
            Toggle { on: true };
        THROUGH_WALLS: "Through walls",
            "Draw the line and the landing mark over terrain",
            Toggle { on: true };
        WIDTH: "Width",
            "How thick the line is, in blocks",
            Slider { min: 0.01, max: 0.2, value: 0.04, decimals: 2 };
    }

    Nametags / nametags: Render, Legit,
        "Enlarges player names and shows health, gamemode, distance, armor and held items" {
        SCALE: "Scale", "",
            Slider { min: 0.5, max: 4.0, value: 1.6, decimals: 1 };
        SIZING: "Sizing",
            "Readable shrinks a tag slightly with distance and never too small to read, Perspective shrinks it like vanilla, Constant keeps one size at any range",
            Enum<Sizing> { default: Sizing::Readable };
        HEALTH: "Health",
            "How much health is left, as a number after the name, a bar above it, or both",
            Enum<Health> { default: Health::Number };
        GAMEMODE: "Gamemode",
            "Show each player's gamemode, and mark one the tab list has never heard of",
            Toggle { on: true };
        DISTANCE: "Distance", "", Toggle { on: true };
        CULL: "Cull",
            "Draw only the nearest tags, up to Max Tags, players and named entities counted together",
            Toggle { on: false };
        MAX_TAGS: "Max Tags", "",
            Slider { min: 1.0, max: 10000.0, value: 500.0, decimals: 0 } if NAMETAGS_CULL;
        ARMOR: "Armor",
            "Draw each player's armor above the name",
            Toggle { on: true };
        HELD: "Held Item",
            "Add the main hand item before the armor and the offhand item after it",
            Toggle { on: true };
        DURABILITY: "Durability",
            "The item's own bar only, or the bar with the uses left or the percentage left written above it",
            Enum<Durability> { default: Durability::Percent } if NAMETAGS_ARMOR;
        ENCHANTS: "Enchants",
            "List each piece's enchantments above it, cut to three letters and a level",
            Toggle { on: true } if NAMETAGS_ARMOR;
        ITEMS: "Items",
            "Show the name of every dropped item within vanilla's 64 block tag range",
            Toggle { on: false };
        ITEM_COUNT: "Item Count",
            "Write the stack size in gray after a dropped item's name when it holds more than one",
            Toggle { on: true } if NAMETAGS_ITEMS;
        ITEM_DISTANCE: "Item Distance",
            "Write the distance after a dropped item's name, as Distance does for players",
            Toggle { on: false } if NAMETAGS_ITEMS;
    }

    Zoom / zoom: Render, Legit,
        "Eases the camera's field of view in on toggle, and back out again" {
        FOV: "Fov",
            "Degrees the camera eases to while zoomed in",
            Slider { min: 1.0, max: 90.0, value: 30.0, decimals: 0 };
        DURATION: "Duration",
            "Seconds the zoom takes to ease in or out",
            Slider { min: 0.05, max: 2.0, value: 0.15, decimals: 2 };
        SLOW_LOOK: "Slow look",
            "Turn slower while zoomed, by the zoomed FOV over the normal one, so the mouse moves the crosshair across the same share of the view",
            Toggle { on: true };
    }

    ExtraHud / extra_hud: Render, Legit,
        "Adds HUD panels: your armor with a low durability warning, and your ping, the time, your speed and the held item's count" {
        SHOWN: "Shown",
            "Which armor slots get a box: all four, all four while any is worn, worn pieces, or pieces below the warning",
            Enum<Shown> { default: Shown::NotEmpty };
        VERTICAL: "Vertical", "Stack the slots in a column instead of a row",
            Toggle { on: false };
        REVERSED: "Reversed", "Boots first instead of the helmet",
            Toggle { on: false };
        BACKGROUND: "Background", "Draw the hotbar's slot frame behind the pieces",
            Toggle { on: true };
        EMPTY_ICONS: "Empty icons", "Draw the inventory's outline icon in an empty slot",
            Toggle { on: true } if EXTRA_HUD_EMPTY;
        DURABILITY: "Durability",
            "The item's own bar only, or the bar with the uses left or the percentage left written beside it",
            Enum<Durability> { default: Durability::Bar };
        WARNING: "Warning", "Show a warning icon over a piece about to break",
            Toggle { on: true };
        MIN_LEFT: "Uses left", "Warn at or below this many uses left",
            Slider { min: 0.0, max: 500.0, value: 20.0, decimals: 0 } if EXTRA_HUD_WARN;
        MIN_PERCENT: "Percent left", "Warn at or below this percentage of durability left",
            Slider { min: 0.0, max: 100.0, value: 10.0, decimals: 0 } if EXTRA_HUD_WARN;
        BOB: "Bob", "How many pixels the warning icon jitters by, 0 for still",
            Slider { min: 0.0, max: 8.0, value: 3.0, decimals: 0 } if EXTRA_HUD_WARN;
        PING: "Ping", "Show the latency the server reports for you, in milliseconds. Nothing in singleplayer",
            Toggle { on: false };
        CLOCK: "Clock", "Show the time on your computer",
            Toggle { on: false };
        SPEED: "Speed", "Show how fast you move horizontally, in blocks per second",
            Toggle { on: false };
        HELD: "Held item count",
            "Show how many of the held item you carry, or of your arrows with a bow or crossbow",
            Toggle { on: false };
    }

    Keystrokes / keystrokes: Render, Legit,
        "Adds a HUD panel of your movement keys, jump, attack and use, lit while you hold them" {
        CPS: "Show CPS", "Write how often you pressed attack and use in the last second",
            Toggle { on: true };
    }

    FightHud / fight_hud: Render, Legit,
        "Adds a HUD panel of the player you are fighting: their attack charge, the hits both ways, totems used and items seen. Shown only in a fight" {
        SWING: "Swing spent", "Point out when their last swing has not charged up again",
            Toggle { on: true };
        SHIELD: "Shield down", "Point out when they lower their shield",
            Toggle { on: true };
        EATING: "Eating", "Point out when they eat or drink",
            Toggle { on: true };
        DIVE: "Mace dive", "Warn when an enemy falls on you with a mace, even before a fight",
            Toggle { on: true };
        GLIDE: "Mace glide", "Warn when an enemy seen with a mace glides toward you, even before a fight",
            Toggle { on: true };
        SOUND: "Sound", "Play a sound as one of these comes up",
            Toggle { on: true };
    }

    Fullbright / fullbright: Render, Legit,
        "Draws the world at full light, either baked into the meshes or as a night vision floor on the lightmap" {
        MODE: "Mode",
            "Lighting bakes full light into every chunk mesh and remeshes the world on a switch. Night Vision raises the lightmap floor instead, with no remesh",
            Enum<FullbrightMode> { default: FullbrightMode::NightVision };
    }

    NoRender / no_render: Render, Legit,
        "Hides overlays, HUD elements and world effects you pick" {
        HURT_CAM: "Hurt camera", "No camera tilt when you take damage or die",
            Toggle { on: false };
        PORTAL: "Portal and nausea", "No portal swirl, nausea overlay or screen warp",
            Toggle { on: false };
        FIRE: "Fire", "No fire overlay while burning",
            Toggle { on: false };
        LIQUID_OVERLAY: "Liquid overlay", "No water texture over the screen underwater",
            Toggle { on: false };
        IN_WALL: "In wall", "No black overlay with your head inside a block",
            Toggle { on: false };
        PUMPKIN: "Pumpkin", "No carved pumpkin blur while wearing one",
            Toggle { on: false };
        VIGNETTE: "Vignette", "No world border warning tint",
            Toggle { on: false };
        TOTEM: "Totem animation", "No item popping up in front of you when a totem triggers",
            Toggle { on: false };
        BOSS_BARS: "Boss bars", "No boss bars at the top of the screen",
            Toggle { on: false };
        SCOREBOARD: "Scoreboard", "No scoreboard sidebar",
            Toggle { on: false };
        POTION_ICONS: "Potion icons", "No effect icons in the top right corner",
            Toggle { on: false };
        TITLES: "Titles", "No title and subtitle text in the middle of the screen",
            Toggle { on: false };
        FOG: "Fog", "No distance fog in air, including a boss's world fog",
            Toggle { on: false };
        LIQUID_FOG: "Liquid fog", "No fog under water or in lava",
            Toggle { on: false };
        BLINDNESS: "Blindness", "No fog, dark sky or dimming from blindness and darkness",
            Toggle { on: false };
        BOSS_SKY: "Boss sky", "No sky darkening or world fog from a boss bar",
            Toggle { on: false };
        WEATHER: "Weather", "No rain or snow and no rain splashes; the rain sound and the darker sky stay",
            Toggle { on: false };
        LIGHTNING: "Lightning flash", "No sky flash when lightning strikes",
            Toggle { on: false };
        FAKE_AIR: "Fake air filter",
            "No faces inside small air pockets sealed in solid blocks, the kind an anti-xray scatters through terrain",
            Toggle { on: false };
        POCKET_SIZE: "Pocket size",
            "The largest sealed pocket, in blocks, that counts as fake",
            Slider { min: 1.0, max: 8.0, value: 1.0, decimals: 0 } if Show::On(offset_of(no_render::FAKE_AIR.0));
    }

    Freecam / freecam: World, Legit,
        "Detaches the camera and leaves your body where it stands" {
        SPEED: "Speed",
            "Blocks per second the detached camera flies at",
            Slider { min: 1.0, max: 60.0, value: 5.0, decimals: 1 };
        SPRINT_SPEED: "Sprint speed", "",
            Slider { min: 1.0, max: 120.0, value: 20.0, decimals: 1 };
        INPUT_MODE: "Input mode",
            "Where left and right click go while detached. Player: what your body faces. Camera: the block or entity under the freecam's crosshair, within your body's reach. None: nowhere",
            Enum<InputMode> { default: InputMode::None };
    }

    AutoMine / auto_mine: World, Normal,
        "Digs a corridor straight ahead, clears a box you mark out, or keeps mining one block" {
        MODE: "Mode",
            "Corridor digs straight ahead. Area clears the box you mark with Define area, top down. OneBlock locks the block you look at and mines it with the held item each time it comes back",
            Enum<MineMode> { default: MineMode::Corridor };
        DEFINE: "Define area",
            "Closes this screen; left click a block for the first corner, right click for the second",
            Button { text: "Define area", key: "define" } if AUTO_MINE_AREA;
        REACH: "Reach",
            "Adjacent mines only the blocks touching you. All mines everything in reach. 3x2 clears a 3 wide, 2 tall slice around you",
            Enum<ReachMode> { default: ReachMode::Wide } if AUTO_MINE_AREA;
        LENGTH: "Length",
            "Columns to dig before switching off, or 0 to keep going",
            Slider { min: 0.0, max: 256.0, value: 0.0, decimals: 0 } if AUTO_MINE_CORRIDOR;
        TURN: "Turn speed",
            "Degrees per second the aim may travel, rolled fresh inside this range for every block",
            Range { min: 45.0, max: 900.0, low: 180.0, high: 400.0, decimals: 0, log: false };
        DELAY: "Delay",
            "Milliseconds between one block breaking and the next being dug, rolled fresh inside this range",
            Range { min: 0.0, max: 600.0, low: 90.0, high: 260.0, decimals: 0, log: false };
        FLUIDS: "Fluids",
            "A block with lava or water behind it: Skip leaves it standing, Stop switches off. A corridor always stops",
            Enum<FluidRule> { default: FluidRule::Skip } if AUTO_MINE_FLUIDS;
        INV_FULL: "Inventory full",
            "Stop switches off with a chat line once nothing more fits; Ignore keeps mining and leaves the drops",
            Enum<InvFull> { default: InvFull::Stop } if AUTO_MINE_AREA;
        LOW_HEALTH: "On low health",
            "Disconnect leaves the server once health drops below the Health setting",
            Enum<LowHealth> { default: LowHealth::Ignore };
        HEALTH: "Health",
            "Disconnect below this many half hearts. The bar stops at 20; type a larger number for more",
            Slider { min: 1.0, max: 20.0, value: 6.0, decimals: 0 } if AUTO_MINE_DISCONNECT;
        PROGRESS: "Progress HUD",
            "Show a bar of how much of the area is cleared",
            Toggle { on: false } if AUTO_MINE_AREA;
        IN_GUI: "Allow in GUI",
            "Keep digging while a screen is open, which no hand could do",
            Toggle { on: false };
    }

    AutoTool / auto_tool: World, Normal,
        "Switches to the best tool in your hotbar for the block you mine" {
        PREFER: "Prefer",
            "The enchantment that decides between two tools of the same speed",
            Enum<ToolPrefer> { default: ToolPrefer::Fortune };
        SILK_ENDER_CHEST: "Silk Touch for ender chests",
            "Only switch to a Silk Touch tool on an ender chest",
            Toggle { on: true };
        FORTUNE_ONLY: "Fortune for ores and crops",
            "Only switch to a Fortune tool on an ore or a crop",
            Toggle { on: false };
        ANTI_BREAK: "Anti break",
            "Never switch to a tool that is nearly broken, and stop mining while you hold one",
            Toggle { on: false };
        KEEP: "Durability to keep",
            "Percent of its durability under which a tool counts as nearly broken",
            Slider { min: 1.0, max: 100.0, value: 10.0, decimals: 0 } if AUTO_TOOL_KEEP;
        SWITCH_BACK: "Switch back",
            "Go back to the slot you were on when you let go of the attack button",
            Toggle { on: false };
        SWITCH_DELAY: "Switch delay",
            "Ticks to wait before switching",
            Slider { min: 0.0, max: 20.0, value: 0.0, decimals: 0 };
        FILTER: "Tool filter",
            "Which tools it may switch to: all of them, only the Tools, or all but those",
            Enum<ItemFilter> { default: ItemFilter::All };
        TOOLS: "Tools",
            "The tools Tool filter reads",
            List { list: &super::auto_tool::TOOLS } if AUTO_TOOL_LIST;
    }

    OreMiner / ore_miner: World, Normal,
        "Walks to the nearest ore Xray, OreESP or Seed Xray shows and mines it" {
        ORES: "Ores",
            "Which ore families are mined; .mine <ore> narrows one run to one of them",
            List { list: &super::ore_miner::ORES };
        SOURCE: "Source",
            "Where the ores come from. Xray takes what Xray or OreESP draws, one of which must be on. Seed Xray takes its predictions and needs a seed. Auto uses Seed Xray while it is on with a seed, otherwise Xray",
            Enum<OreSource> { default: OreSource::Auto };
        RANGE: "Range",
            "How far from you in blocks ores are looked for",
            Slider { min: 16.0, max: 256.0, value: 64.0, decimals: 0 };
        MIN_Y: "Min Y",
            "The lowest y an ore is mined at",
            Slider { min: -64.0, max: 320.0, value: -64.0, decimals: 0 };
        MAX_Y: "Max Y",
            "The highest y an ore is mined at",
            Slider { min: -64.0, max: 320.0, value: 320.0, decimals: 0 };
        DIG: "Dig to ores",
            "Dig through blocks where that is quicker than walking around. Off walks only",
            Toggle { on: true };
        VEIN: "Follow veins",
            "After an ore breaks, mine the ores of the same kind touching it before looking further",
            Toggle { on: true };
        AMOUNT: "Amount",
            "Ore blocks to mine before switching off, or 0 to keep going",
            Slider { min: 0.0, max: 512.0, value: 0.0, decimals: 0 };
        HOME: "Return home",
            "After the amount is mined, walk back to the home block before switching off",
            Toggle { on: false };
        SET_HOME: "Set home here",
            "Stores the block you stand in as home; kept until you leave the server",
            Button { text: "Set home here", key: "set_home" } if Show::On(offset_of(ore_miner::HOME.0));
        TURN: "Turn speed",
            "Degrees per second the aim may travel, rolled fresh inside this range for every block",
            Range { min: 45.0, max: 900.0, low: 180.0, high: 400.0, decimals: 0, log: false };
        DELAY: "Delay",
            "Milliseconds between one block breaking and the next being dug, rolled fresh inside this range",
            Range { min: 0.0, max: 600.0, low: 90.0, high: 260.0, decimals: 0, log: false };
        FLUIDS: "Fluids",
            "An ore with lava or water behind it: Skip leaves it standing, Stop switches off",
            Enum<FluidRule> { default: FluidRule::Skip };
        INV_FULL: "Inventory full",
            "Stop switches off with a chat line once nothing more fits; Ignore keeps mining and leaves the drops",
            Enum<InvFull> { default: InvFull::Stop };
        LOW_HEALTH: "On low health",
            "Disconnect leaves the server once health drops below the Health setting",
            Enum<LowHealth> { default: LowHealth::Ignore };
        HEALTH: "Health",
            "Disconnect below this many half hearts. The bar stops at 20; type a larger number for more",
            Slider { min: 1.0, max: 20.0, value: 6.0, decimals: 0 } if ORE_MINER_DISCONNECT;
        IN_GUI: "Allow in GUI",
            "Keep digging while a screen is open, which no hand could do",
            Toggle { on: false };
    }

    AutoBuild / builder: World, Normal,
        "Builds the placed schematic block by block" {
        MODE: "Mode",
            "Legit turns the camera to every click. Fast sends Blocks per tick clicks with a look the camera does not show",
            Enum<BuildMode> { default: BuildMode::Legit };
        BREAK: "Break",
            "All mismatches also clears blocks where the schematic has air. Only where a block goes leaves those standing",
            Enum<BreakMode> { default: BreakMode::All };
        PER_TICK: "Blocks per tick",
            "Clicks sent per tick in Fast mode",
            Slider { min: 1.0, max: 8.0, value: 2.0, decimals: 0 } if AUTO_BUILD_FAST;
        DIG: "Dig on the way",
            "Routes may dig through blocks where that is quicker than walking around. Off walks, pillars and bridges only",
            Toggle { on: true };
        SCAFFOLD: "Remove scaffolding",
            "At the end, break the blocks routes put down outside the schematic",
            Toggle { on: true };
        FLY: "Fly in creative",
            "In creative, fly between spots instead of walking, pillaring and bridging; the flight you had is put back at the end",
            Toggle { on: true };
        AIR: "Air place",
            "Place blocks with nothing beside them by clicking the empty cell itself. Vanilla servers accept it; anti-cheat plugins may not",
            Toggle { on: false };
        TURN: "Turn speed",
            "Degrees per second the aim may travel, rolled fresh inside this range for every block",
            Range { min: 45.0, max: 900.0, low: 180.0, high: 400.0, decimals: 0, log: false };
        DELAY: "Delay",
            "Milliseconds before each block is placed or dug, rolled fresh inside this range",
            Range { min: 0.0, max: 600.0, low: 40.0, high: 120.0, decimals: 0, log: false };
        IN_GUI: "Allow in GUI",
            "Keep building while a screen is open, which no hand could do",
            Toggle { on: false };
        FLUIDS: "Fluids",
            "Pour the schematic's water and lava with buckets, waterlog blocks, and take away sources where air goes. Off leaves fluids as they are",
            Toggle { on: true };
        REFILL: "Refill water",
            "In survival, once every water bucket is poured, fill the empty ones at a water source that refills itself, then go on",
            Toggle { on: true } if AUTO_BUILD_FLUIDS;
        SIGNS: "Sign text",
            "Write the schematic's text on the signs it places. Text on the back takes a second click on the sign, which Legit sends only if you look at it within 5 seconds",
            Toggle { on: true };
    }

    AutoFarm / farmer: World, Normal,
        "Harvests the crop around where you switch it on, then walks back there and stops" {
        CROP: "Crop",
            "What is harvested. Sugar cane breaks the second block of every stalk two or more high and leaves the bottom block to grow",
            Enum<Crop> { default: Crop::SugarCane };
        RANGE: "Range",
            "How far from where it was switched on, in blocks across the ground, stalks are harvested. Read when it switches on",
            Slider { min: 4.0, max: 128.0, value: 32.0, decimals: 0 };
        COLLECT: "Collect drops",
            "After the last stalk, walk to the dropped items of the crop in range before going back",
            Toggle { on: true };
        TURN: "Turn speed",
            "Degrees per second the aim may travel, rolled fresh inside this range for every block",
            Range { min: 45.0, max: 900.0, low: 180.0, high: 400.0, decimals: 0, log: false };
        DELAY: "Delay",
            "Ticks to wait after a stalk breaks before the next is hit",
            Slider { min: 0.0, max: 40.0, value: 0.0, decimals: 0 };
        RENDER: "Render",
            "Show the start block, the stalk being broken and the nearest stalks to go in the world",
            Toggle { on: true };
        HUD: "Progress HUD",
            "Show the state, the stalks harvested and to go, and a bar of the share done",
            Toggle { on: true };
        IN_GUI: "Allow in GUI",
            "Keep harvesting while a screen is open, which no hand could do",
            Toggle { on: false };
    }

    VillagerRoller / villager_roller: World, Normal,
        "Breaks and re-places the lectern you look at until its librarian sells a trade on your list. Never trades" {
        TRADES: "Trades",
            "One per line: an enchantment or item, then a lowest level and a highest price if you want them, such as mending, unbreaking 3 or fire aspect 2 max 20",
            Text { max_len: 4096, default: "", expand: true, hint: "One trade per line" };
        AUTO_TOOL: "Auto tool",
            "Break the lectern with the fastest tool in your hotbar, an axe if you have one. Off uses whatever you hold",
            Toggle { on: false };
        CHASE: "Chase item",
            "Walk to the dropped lectern when you have none to place, then back to where you stood",
            Toggle { on: true };
        TIMEOUT: "Timeout",
            "Seconds the villager may take to lose or take the job, and the lectern to be placed, before it stops with an error",
            Slider { min: 5.0, max: 120.0, value: 30.0, decimals: 0 };
        TURN: "Turn speed",
            "Degrees per second the aim may travel, rolled fresh inside this range for every step",
            Range { min: 45.0, max: 900.0, low: 180.0, high: 400.0, decimals: 0, log: false };
        DELAY: "Delay",
            "Milliseconds before each break, place and click, rolled fresh inside this range",
            Range { min: 0.0, max: 1000.0, low: 90.0, high: 260.0, decimals: 0, log: false };
        RENDER: "Render",
            "Outline the lectern it works on in the world, through walls",
            Toggle { on: true };
    }

    AutoBreed / auto_breed: World, Legit,
        "Walks to animals and feeds them in pairs from your hotbar so they breed" {
        ANIMALS: "Animals",
            "Which animals it feeds",
            List { list: &super::entities::BREED };
        WALK: "Walk",
            "Walk to animals out of reach. Off feeds only those you can reach from where you stand. It never walks to foxes, armadillos or hoglins",
            Toggle { on: true };
        RANGE: "Range",
            "Blocks from where you switched it on that it walks to animals in",
            Slider { min: 4.0, max: 48.0, value: 16.0, decimals: 0 };
        KEEP: "Keep food",
            "Items left in each stack of food",
            Slider { min: 0.0, max: 63.0, value: 0.0, decimals: 0 };
        MOST: "Max animals",
            "Stop starting new pairs of a kind once this many of it, young included, are within Range. 0 never stops",
            Slider { min: 0.0, max: 200.0, value: 0.0, decimals: 0 };
        BABIES: "Feed babies",
            "With nothing to breed, feed babies in reach once a minute each so they grow faster",
            Toggle { on: false };
        TURN: "Turn speed",
            "Degrees per second the aim may travel, rolled fresh inside this range for every animal",
            Range { min: 45.0, max: 900.0, low: 180.0, high: 400.0, decimals: 0, log: false };
        DELAY: "Delay",
            "Milliseconds before a click after a slot change or another click, rolled fresh inside this range",
            Range { min: 0.0, max: 1000.0, low: 90.0, high: 260.0, decimals: 0, log: false };
        FEEDBACK: "Feedback",
            "Say over the hotbar which animal you have too little food for",
            Toggle { on: true };
    }

    Scaffold / scaffold: World, Blatant,
        "Places blocks under you as you walk off edges" {
        MODE: "Mode",
            "Legit only sneaks at edges. GodBridge places under you with a look the camera does not show. TellyBridge jumps and fills your starting layer from the air. Blatant places under you every tick with no sneak or turn, which every anticheat flags",
            Enum<ScaffoldMode> { default: ScaffoldMode::GodBridge };
        DELAY: "Delay",
            "Ticks to wait after a placement before the next",
            Slider { min: 0.0, max: 10.0, value: 0.0, decimals: 0 };
        AUTO_BLOCK: "AutoBlock",
            "Select the hotbar slot with the most usable blocks when you are not holding any, and go back on disable",
            Toggle { on: true };
        EXPAND: "Expand",
            "How close in blocks you must be to a side of your block before the hole beside it is filled. 0 never",
            Slider { min: 0.0, max: 0.5, value: 0.3, decimals: 2 };
        TOWER: "Tower",
            "How you climb while jump is held: Jump and Step jump every ground tick, Motion launches at 0.42 and pulls down past a block, Smooth jumps every third ground tick",
            Enum<Tower> { default: Tower::Off };
        BLOCKS: "Blocks",
            "Which blocks may be used: any, all but the filter, or only the filter",
            Enum<BlockFilter> { default: BlockFilter::All };
        FILTER: "Filter blocks",
            "The blocks Blacklist leaves out or Whitelist allows",
            List { list: &super::esp::blocks::SCAFFOLD } if SCAFFOLD_FILTERED;
        PITCH_CHECK: "Pitch check",
            "Only work while you look down at least Pitch angle",
            Toggle { on: false };
        PITCH_ANGLE: "Pitch angle",
            "Degrees below level your camera must look",
            Slider { min: 0.0, max: 90.0, value: 60.0, decimals: 0 } if Show::On(offset_of(scaffold::PITCH_CHECK.0));
        BLOCK_COUNT: "Block count",
            "Show how many of the held block you carry, under the crosshair",
            Toggle { on: false };
        SNEAK_DELAY: "Sneak delay",
            "Milliseconds the edge sneak is held after the edge, rolled fresh inside this range for each sneak",
            Range { min: 0.0, max: 1000.0, low: 60.0, high: 140.0, decimals: 0, log: false } if SCAFFOLD_LEGIT;
        REQUIRE_SNEAK: "Require sneak",
            "Only sneak at edges while you hold sneak, and lift your sneak away from them",
            Toggle { on: false } if SCAFFOLD_LEGIT;
        ACTIVATION: "Activation blocks",
            "Blocks you must place by hand under you before it takes over. 0 starts at once",
            Slider { min: 0.0, max: 10.0, value: 0.0, decimals: 0 } if SCAFFOLD_BRIDGE;
        REQUIRE_RIGHT_CLICK: "Require right click",
            "Only bridge while the use key is held",
            Toggle { on: false } if SCAFFOLD_TELLY;
        Y_INCREASE: "Y increase",
            "Blocks a jump may climb above the starting layer before placing stops, one more or less now and then",
            Slider { min: 0.0, max: 10.0, value: 3.0, decimals: 0 } if SCAFFOLD_TELLY;
        BLOCKS_PER_TICK: "Blocks per tick",
            "Most blocks placed in one tick, so a gap behind you fills at once",
            Slider { min: 1.0, max: 6.0, value: 2.0, decimals: 0 } if SCAFFOLD_BLATANT;
        AHEAD: "Ahead distance",
            "Blocks ahead along your walk keys to place, while standing on a block",
            Slider { min: 0.0, max: 1.0, value: 0.0, decimals: 2 } if SCAFFOLD_BLATANT;
        SEARCH_RANGE: "Search range",
            "Blocks around you to look for a cell to build from when the one under you has nothing beside it",
            Slider { min: 0.0, max: 6.0, value: 4.0, decimals: 0 } if SCAFFOLD_BLATANT;
        TURN: "Turn speed",
            "Degrees per tick the sent look may turn, rolled fresh inside this range every tick",
            Range { min: 1.0, max: 90.0, low: 30.0, high: 55.0, decimals: 0, log: false };
        REACH: "Reach",
            "Blocks from your eye a click may reach. The server allows your block reach, 4.5 in survival, plus 1",
            Slider { min: 2.0, max: 6.0, value: 4.4, decimals: 1 };
    }

    AirPlace / air_place: World, Blatant,
        "Places the held block where your crosshair points, with nothing there to place against" {
        RENDER: "Render",
            "Outline the cell a right click would fill",
            Toggle { on: true };
        CUSTOM_RANGE: "Custom range",
            "Reach the cell at Range instead of your block reach",
            Toggle { on: false };
        RANGE: "Range",
            "Blocks from your eye to the cell. The server allows your block reach, 4.5 in survival, plus 1",
            Slider { min: 0.0, max: 6.0, value: 5.0, decimals: 1 } if AIR_PLACE_RANGE;
    }

    Flight / flight: Movement, Blatant,
        "Flies without the server having granted it, at creative speed" {
        MODE: "Mode",
            "Abilities flies as creative mode does. Velocity sets your motion each tick, never claiming flight",
            Enum<FlyMode> { default: FlyMode::Abilities };
        SPEED: "Speed",
            "Flying speed, where 0.05 is what creative mode gives you and sprinting doubles it. Velocity moves ten times this a tick, fifteen sprinting",
            Slider { min: 0.0, max: 0.3, value: 0.05, decimals: 2 };
        VERTICAL_SPEED_MATCH: "Vertical speed match",
            "Rise and sink at ten times Speed, as fast as you move across, instead of five",
            Toggle { on: false } if FLIGHT_VELOCITY;
        NO_SNEAK: "No sneak",
            "Never crouch: the sneak key only sinks, and the ground does not slow you",
            Toggle { on: false } if FLIGHT_VELOCITY;
        SCROLL_BOOST: "Scroll boost",
            "Dash once per wheel notch while Left Alt is held, as Dash's Scroll boost does",
            Toggle { on: false };
        BOOST_STRENGTH: "Boost strength",
            "Blocks a tick each notch adds along your look",
            Slider { min: 0.1, max: 8.0, value: 4.0, decimals: 1 } if FLIGHT_SCROLL;
        ANTI_KICK: "Anti kick",
            "How the server's floating counter is reset: Drop falls for a tick, Packet reports a fall that did not happen",
            Enum<AntiKick> { default: AntiKick::Packet };
        EVERY: "Anti kick every",
            "Ticks of flight between resets, well under the 80 a server allows",
            Slider { min: 1.0, max: 200.0, value: 20.0, decimals: 0 };
        FOR: "Anti kick for",
            "Ticks each reset lasts, which under Drop is how far you sag. Packet always uses at least 5",
            Slider { min: 1.0, max: 20.0, value: 1.0, decimals: 0 };
    }

    FlyFollower / fly_follower: Movement, Blatant,
        "Flies after a player with Flight. Start it with .flyfollow and a name, or with its Key" {
        DISTANCE: "Distance",
            "Blocks from the player to stop at",
            Slider { min: 1.0, max: 16.0, value: 3.0, decimals: 1 };
        POSITION: "Position",
            "Nearest stays on the side you come from, Behind keeps out of their view, Above hovers over them and Orbit circles them",
            Enum<FollowPosition> { default: FollowPosition::Nearest };
        ORBIT_SPEED: "Orbit speed",
            "Degrees a second around them",
            Slider { min: 10.0, max: 360.0, value: 90.0, decimals: 0 } if FLY_FOLLOWER_ORBIT;
        SPEED_CAP: "Speed cap",
            "The most it flies, times your own sprinting speed at Flight's Speed",
            Slider { min: 0.5, max: 2.0, value: 1.1, decimals: 2 };
        CATCH_UP: "Catch-up boost",
            "Fly at Catch-up cap from Catch-up from blocks away until you have caught up",
            Toggle { on: true };
        CATCH_UP_CAP: "Catch-up cap",
            "The speed cap while catching up. Nothing changes when it is under Speed cap",
            Slider { min: 0.5, max: 2.5, value: 1.5, decimals: 2 } if FLY_FOLLOWER_CATCH_UP;
        CATCH_UP_FROM: "Catch-up from",
            "Blocks away at which catching up starts",
            Slider { min: 4.0, max: 64.0, value: 20.0, decimals: 0 } if FLY_FOLLOWER_CATCH_UP;
        CHASE_LOST: "Chase when lost",
            "Seconds to keep to their last course once they are out of sight. 0 gives up at once",
            Slider { min: 0.0, max: 30.0, value: 5.0, decimals: 0 };
        KEY: "Key",
            "Follows the player nearest your crosshair, and stops when pressed on nobody new. While it is set the module stays on and waits for it",
            Key { default: Bound::Unbound };
    }

    ElytraFly / elytra_fly: Movement, Blatant,
        "Gives you more control over your elytra" {
        MODE: "Mode",
            "Vanilla steers the glide with the walk keys. Packet adds a creative-flight claim and glide packets. Pitch40 gains and spends height on its own. Bounce skims the ground, reopening the glide each time it closes",
            Enum<ElytraMode> { default: ElytraMode::Vanilla };
        AUTO_TAKE_OFF: "Auto take off",
            "Open the glide once jump has been held for 8 ticks, with no second press",
            Toggle { on: false } if ELYTRA_STEERED;
        FALL_MULTIPLIER: "Fall multiplier",
            "Share of the glide's own descent kept each tick. 0 holds your height",
            Slider { min: 0.0, max: 1.0, value: 0.01, decimals: 2 } if ELYTRA_STEERED;
        HORIZONTAL_SPEED: "Horizontal speed",
            "Blocks a tick while a walk key is held",
            Slider { min: 0.0, max: 10.0, value: 1.0, decimals: 2 } if ELYTRA_STEERED;
        VERTICAL_SPEED: "Vertical speed",
            "Twice the blocks a tick added while jump or sneak is held",
            Slider { min: 0.0, max: 10.0, value: 1.0, decimals: 2 } if ELYTRA_STEERED;
        ACCELERATION: "Acceleration",
            "Build up to Horizontal speed instead of starting at it",
            Toggle { on: false } if ELYTRA_STEERED;
        ACCELERATION_STEP: "Acceleration step",
            "Tenths of a block a tick added to the speed each tick a walk key is held",
            Slider { min: 0.1, max: 5.0, value: 1.0, decimals: 1 } if ELYTRA_ACCELERATION;
        ACCELERATION_START: "Acceleration start",
            "Blocks a tick added on top of each step",
            Slider { min: 0.0, max: 5.0, value: 0.0, decimals: 2 } if ELYTRA_ACCELERATION;
        STOP_IN_WATER: "Stop in water",
            "Close the glide on touching water",
            Toggle { on: true } if ELYTRA_NOT_BOUNCE;
        NO_UNLOADED_CHUNKS: "No unloaded chunks",
            "Stop short of chunks that have not arrived yet",
            Toggle { on: true };
        AUTO_HOVER: "Auto hover",
            "While sneak is held, sink to 0.3 above the ground and hold there",
            Toggle { on: false } if ELYTRA_NOT_BOUNCE;
        NO_CRASH: "No crash",
            "Stop moving forward when a block lies ahead",
            Toggle { on: false } if ELYTRA_NOT_BOUNCE;
        CRASH_LOOK_AHEAD: "Crash look ahead",
            "Blocks ahead No crash looks for a wall",
            Slider { min: 1.0, max: 15.0, value: 5.0, decimals: 0 } if ELYTRA_CRASH;
        INSTA_DROP: "Insta drop",
            "When switched off mid-glide, claim the ground until the server closes the glide",
            Toggle { on: false } if ELYTRA_NOT_BOUNCE;
        PITCH40_LOWER: "Pitch40 lower bounds",
            "Height at which the dive turns into a climb",
            Slider { min: -128.0, max: 360.0, value: 80.0, decimals: 0 } if ELYTRA_PITCH40;
        PITCH40_UPPER: "Pitch40 upper bounds",
            "Height at which the climb turns back into a dive. You must be above it to start",
            Slider { min: -128.0, max: 360.0, value: 120.0, decimals: 0 } if ELYTRA_PITCH40;
        PITCH40_SPEED: "Pitch40 rotate speed",
            "Degrees a tick the pitch rises while climbing",
            Slider { min: 1.0, max: 20.0, value: 15.0, decimals: 0 } if ELYTRA_PITCH40;
        AUTO_JUMP: "Auto jump",
            "Hold jump for you",
            Toggle { on: true } if ELYTRA_BOUNCE;
        YAW_LOCK: "Yaw lock",
            "None leaves the yaw alone, Smart turns to the nearest eighth of a turn, Simple to Yaw",
            Enum<YawLock> { default: YawLock::Smart } if ELYTRA_BOUNCE;
        YAW: "Yaw",
            "The yaw Simple turns to",
            Slider { min: 0.0, max: 360.0, value: 0.0, decimals: 0 } if ELYTRA_YAW;
        PITCH_LOCK: "Pitch lock",
            "Hold the pitch at Pitch",
            Toggle { on: true } if ELYTRA_BOUNCE;
        PITCH: "Pitch",
            "Degrees below level to look",
            Slider { min: 0.0, max: 90.0, value: 85.0, decimals: 0 } if ELYTRA_PITCH;
        RESTART: "Restart",
            "Reopen the glide after the server pulls you back",
            Toggle { on: true } if ELYTRA_BOUNCE;
        RESTART_DELAY: "Restart delay",
            "Ticks to wait before reopening the glide after the server pulls you back",
            Slider { min: 0.0, max: 20.0, value: 7.0, decimals: 0 } if ELYTRA_RESTART;
        SPRINT: "Sprint constantly",
            "Sprint in the air too. Off sprints only on the ground while gliding, which some anticheats need",
            Toggle { on: true } if ELYTRA_BOUNCE;
        MANUAL_TAKEOFF: "Manual takeoff",
            "Leave opening the glide to you",
            Toggle { on: false } if ELYTRA_BOUNCE;
        REPLACE: "Elytra replace",
            "Swap a worn elytra near breaking for a healthier one from your inventory",
            Toggle { on: false };
        REPLACE_DURABILITY: "Replace durability",
            "Uses left at which the worn elytra is swapped",
            Slider { min: 1.0, max: 431.0, value: 2.0, decimals: 0 } if Show::On(offset_of(elytra_fly::REPLACE.0));
        REPLENISH: "Replenish fireworks",
            "Move rockets into Replenish slot when the hotbar has none",
            Toggle { on: false };
        REPLENISH_SLOT: "Replenish slot",
            "Hotbar slot, 1 to 9, the rockets go to",
            Slider { min: 1.0, max: 9.0, value: 9.0, decimals: 0 } if Show::On(offset_of(elytra_fly::REPLENISH.0));
        AUTO_PILOT: "Auto pilot",
            "Hold forward while gliding above Minimum height",
            Toggle { on: false } if ELYTRA_STEERED;
        USE_FIREWORKS: "Use fireworks",
            "Use a rocket from the hotbar every Firework delay seconds of glide",
            Toggle { on: false } if ELYTRA_PILOT;
        FIREWORK_DELAY: "Firework delay",
            "Seconds between rockets",
            Slider { min: 1.0, max: 20.0, value: 8.0, decimals: 1 } if ELYTRA_FIREWORKS;
        MIN_HEIGHT: "Minimum height",
            "Height below which Auto pilot lets go of forward",
            Slider { min: -128.0, max: 260.0, value: 120.0, decimals: 0 } if ELYTRA_PILOT;
    }

    Sneak / sneak: Movement, Legit,
        "Holds sneak on whether or not the key is pressed" {}

    AutoWalk / auto_walk: Movement, Legit,
        "Holds forward on whether or not the key is pressed" {
        PAUSE_ON_SCREEN: "Pause on screen",
            "Stop walking while a screen is open, as a hand on the keys would",
            Toggle { on: false };
        SPRINT: "Sprint", "Hold the sprint key too",
            Toggle { on: true };
        AUTO_JUMP: "Auto jump",
            "Jump up one-block steps in the way, as the Auto-Jump option does, whatever that option is set to",
            Toggle { on: true };
    }

    InventoryMove / inventory_move: Movement, Normal,
        "Lets you walk and turn with your inventory or a container open" {
        JUMP: "Jump",
            "Jump with a container open. Space then no longer repeats the last trade or recipe",
            Toggle { on: true };
        SNEAK: "Sneak",
            "Sneak with a container open. A shift click sneaks too while both are on the same key",
            Toggle { on: true };
        SPRINT: "Sprint", "Sprint with a container open",
            Toggle { on: true };
        ARROWS: "Arrows rotate",
            "Turn the camera with the arrow keys while a container is open",
            Toggle { on: true };
        ROTATE_SPEED: "Rotate speed",
            "Degrees per second the arrow keys turn",
            Slider { min: 10.0, max: 360.0, value: 80.0, decimals: 0 } if INVENTORY_MOVE_ARROWS;
    }

    NoFall / no_fall: Movement, Blatant,
        "Reports you as standing on the ground while you fall, so the server charges no fall damage" {
        PAUSE_ON_MACE: "Pause on mace",
            "Take the fall while holding a mace, whose smash attack is paid for with the distance fallen",
            Toggle { on: true };
    }

    AntiHunger / anti_hunger: Movement, Blatant,
        "Uses less hunger, by not telling the server that you sprint or touch the ground" {
        SPRINT: "Sprint",
            "Keep your sprint from the server, so running costs no hunger. Your hits lose the sprint's extra knockback",
            Toggle { on: true };
        ON_GROUND: "On ground",
            "Report you as in the air while you stand or walk, so jumping costs almost no hunger either. Sword hits lose their sweep",
            Toggle { on: true };
    }

    VClip / vclip: Movement, Blatant,
        "Moves you straight up or down by a set number of blocks, then switches itself off" {
        DISTANCE: "Distance",
            "Whole blocks to move, negative for down. Past 20 a vanilla server puts you back",
            Slider { min: -50.0, max: 50.0, value: 5.0, decimals: 0 };
    }

    Dash / dash: Movement, Blatant,
        "Throws you the way you are looking" {
        STRENGTH: "Strength",
            "Blocks a tick added along your look. Past 10 in one tick a vanilla server puts you back",
            Slider { min: 0.1, max: 8.0, value: 4.0, decimals: 1 };
        SCROLL_BOOST: "Scroll boost",
            "Stay on and dash once per wheel notch while Left Alt is held. With Auto boost off and no Key set, it dashes once and switches itself off",
            Toggle { on: false };
        AUTO_BOOST: "Auto boost",
            "Stay on and dash on a timer",
            Toggle { on: false };
        INTERVAL: "Interval",
            "Ticks between dashes. 0 dashes every tick",
            Slider { min: 0.0, max: 120.0, value: 20.0, decimals: 0 } if DASH_AUTO;
        KEY: "Key",
            "Dashes once per press, with no screen open. The module stays on while a key is set",
            Key { default: Bound::Unbound };
    }

    AirJump / air_jump: Movement, Blatant,
        "Lets you jump in the air" {
        MAINTAIN_LEVEL: "Maintain level",
            "Hold jump to keep jumping at the height of your last air jump. Sneak in the air lowers it by a block",
            Toggle { on: false };
    }

    AutoWindCharge / auto_wind_charge: Movement, Normal,
        "Jump in survival to throw a wind charge at your feet, then go back to the item you held" {
        TRIGGER: "Trigger",
            "Jump throws with every jump, except while sneaking. Double tap needs jump pressed twice. Key uses its own key",
            Enum<WindTrigger> { default: WindTrigger::Jump };
        KEY: "Key",
            "Throws once per press, with no screen open",
            Key { default: Bound::Unbound } if WIND_CHARGE_KEY;
        ROTATE: "Rotate",
            "Legit turns your camera down. Silent turns only the look sent to the server. Snap sends a look straight down at once",
            Enum<ThrowRotate> { default: ThrowRotate::Legit };
        TURN: "Turn speed",
            "Degrees per second the aim may travel, rolled fresh inside this range for every throw",
            Range { min: 90.0, max: 1800.0, low: 350.0, high: 500.0, decimals: 0, log: false } if WIND_CHARGE_TURN;
        LOOK_BACK: "Look back",
            "Turn the camera back to where you were looking after the throw",
            Toggle { on: true } if WIND_CHARGE_LEGIT;
        WINDOW: "Double tap window",
            "Milliseconds the second press may come after the first",
            Slider { min: 100.0, max: 600.0, value: 350.0, decimals: 0 } if WIND_CHARGE_WINDOW;
        DELAY: "Throw delay",
            "Milliseconds between the press and the start of the throw, rolled fresh inside this range",
            Range { min: 0.0, max: 1000.0, low: 0.0, high: 0.0, decimals: 0, log: false };
        SWITCH: "Switch delay",
            "Milliseconds between switching to the wind charge and throwing it, rolled fresh inside this range",
            Range { min: 0.0, max: 500.0, low: 0.0, high: 50.0, decimals: 0, log: false };
        BACK: "Swap back delay",
            "Milliseconds after the throw before the item you held comes back, rolled fresh inside this range",
            Range { min: 50.0, max: 1000.0, low: 50.0, high: 100.0, decimals: 0, log: false };
        SWAP_BACK: "Swap back",
            "Go back to the item you were holding once the wind charge is thrown",
            Toggle { on: true };
        MAX_HEIGHT: "Max height",
            "With Wait for landing off, only throw with a block within this many blocks under you. The burst reaches 2.4",
            Slider { min: 0.5, max: 5.0, value: 2.0, decimals: 1 };
        LANDING: "Wait for landing",
            "Throw from the ground, holding your jump back until then. Thrown in the air it launches you far lower",
            Toggle { on: true };
        JUMP: "Jump",
            "Jump on the same tick as a throw made from the ground",
            Toggle { on: true };
        FEEDBACK: "Feedback",
            "Say over the hotbar when you have no wind charges",
            Toggle { on: true };
    }

    PearlCatch / pearl_catch: Movement, Normal,
        "On a key press, throws an ender pearl straight up and a wind charge after it, so you teleport to where they meet" {
        KEY: "Key",
            "Throws once per press, with no screen open",
            Key { default: Bound::Key(KeyCode::KeyH) };
        ROTATE: "Rotate",
            "Legit turns your camera up. Silent turns only the look sent to the server. Snap sends a look straight up at once",
            Enum<ThrowRotate> { default: ThrowRotate::Legit };
        TURN: "Turn speed",
            "Degrees per second the aim may travel, rolled fresh inside this range for every throw",
            Range { min: 90.0, max: 1800.0, low: 350.0, high: 500.0, decimals: 0, log: false } if PEARL_CATCH_TURN;
        LOOK_BACK: "Look back",
            "Turn the camera back to where you were looking after the throws",
            Toggle { on: true } if PEARL_CATCH_LEGIT;
        DELAY: "Charge delay",
            "Milliseconds between the pearl and the wind charge, rolled fresh inside this range. Longer takes you higher and misses more often",
            Range { min: 50.0, max: 500.0, low: 100.0, high: 100.0, decimals: 0, log: false };
        SWITCH: "Switch delay",
            "Milliseconds between switching to an item and throwing it, rolled fresh inside this range",
            Range { min: 0.0, max: 500.0, low: 0.0, high: 50.0, decimals: 0, log: false };
        BACK: "Swap back delay",
            "Milliseconds after the wind charge before the item you held comes back, rolled fresh inside this range",
            Range { min: 50.0, max: 1000.0, low: 50.0, high: 100.0, decimals: 0, log: false };
        SWAP_BACK: "Swap back",
            "Go back to the item you were holding once both are thrown",
            Toggle { on: true };
        FEEDBACK: "Feedback",
            "Say over the hotbar when you are missing an item",
            Toggle { on: true };
    }

    ElytraSwap / elytra_swap: Combat, Normal,
        "Swaps your elytra for a chestplate over a target so you fall on it with the mace, and back when you are launched up. Keep the chestplate or elytra you are not wearing in your hotbar" {
        KEY: "Key",
            "Swaps elytra and chestplate once per press, with no screen open",
            Key { default: Bound::Unbound };
        DROP: "Drop on targets",
            "While gliding, put the chestplate on when the fall from there would bring a target in reach. Needs a mace in your hotbar",
            Toggle { on: true };
        MIN_DROP: "Min drop",
            "Blocks you must fall after the swap before reaching the target. More hits harder and gives it longer to move",
            Slider { min: 2.0, max: 25.0, value: 5.0, decimals: 1 } if Show::On(offset_of(elytra_swap::DROP.0));
        LAND: "Chestplate on landing",
            "Put the chestplate back on once a glide ends on the ground",
            Toggle { on: true };
        RISE: "Elytra when launched",
            "Put the elytra on when a wind charge or Wind Burst throws you up. Press jump in the air to open it",
            Toggle { on: true };
        SWITCH: "Switch delay",
            "Milliseconds between switching to the item and putting it on, rolled fresh inside this range",
            Range { min: 0.0, max: 500.0, low: 0.0, high: 50.0, decimals: 0, log: false };
        FEEDBACK: "Feedback",
            "Say over the hotbar when it drops you and when you are missing an item",
            Toggle { on: true };
    }

    FastElytra / fast_elytra: Movement, Normal,
        "Right click a firework rocket with an elytra on to take off, with no jump and no second press of the jump key. Sneak to set the rocket off as a firework instead" {
        SWAP: "Put on elytra",
            "With no elytra on, put on one from your hotbar first. Your chestplate goes to its slot",
            Toggle { on: false };
        SWITCH: "Switch delay",
            "Milliseconds between switching to the elytra and putting it on, rolled fresh inside this range",
            Range { min: 0.0, max: 500.0, low: 0.0, high: 50.0, decimals: 0, log: false } if Show::On(offset_of(fast_elytra::SWAP.0));
        FEEDBACK: "Feedback",
            "Say over the hotbar when it could not take off",
            Toggle { on: true };
    }

    AutoDtap / auto_dtap: Combat, Blatant,
        "After you hit someone, puts obsidian by them and sets off two end crystals, the second as soon as it deals full damage. Needs crystals in your hotbar or offhand and obsidian in your hotbar" {
        TARGETS: "Targets",
            "Which entity kinds may be targeted, shared with TriggerBot and AimAssist",
            List { list: &super::entities::LIST };
        MIN_DAMAGE: "Min damage",
            "Least a crystal must deal the target, where 2 is one heart",
            Slider { min: 0.0, max: 36.0, value: 6.0, decimals: 1 };
        MAX_SELF: "Max self damage",
            "Most a crystal may deal you",
            Slider { min: 0.0, max: 36.0, value: 8.0, decimals: 1 };
        ANTI_SUICIDE: "Anti suicide",
            "Never place or break a crystal that would take all your health, absorption included",
            Toggle { on: true };
        PLACE_DELAY: "Place delay",
            "Milliseconds between placements, rolled fresh inside this range",
            Range { min: 0.0, max: 500.0, low: 0.0, high: 50.0, decimals: 0, log: false };
        BREAK_DELAY: "Break delay",
            "Milliseconds from placing a crystal to hitting it, rolled fresh inside this range. It also has to show up first, which takes your ping",
            Range { min: 0.0, max: 500.0, low: 0.0, high: 50.0, decimals: 0, log: false };
        GAP: "Second hit",
            "Ticks from the hit that started the target's damage cooldown to hitting the second crystal. The cooldown is 10 ticks, and a crystal inside it only deals what it has over the hit before",
            Slider { min: 0.0, max: 20.0, value: 11.0, decimals: 0 };
        REPLACE: "Replace",
            "When the second crystal may go on the base of the first. Legit waits for the server to remove the first. Fast places the tick after the hit. Same tick places in the hit's own tick, which no hand does, so anticheats such as Grim may flag it",
            Enum<CrystalReplace> { default: CrystalReplace::Fast };
        TURN: "Turn speed",
            "Degrees per second the sent look may travel, rolled fresh inside this range for every new spot",
            Range { min: 90.0, max: 1800.0, low: 800.0, high: 1200.0, decimals: 0, log: false };
        MOVE_FIX: "Move fix",
            "While the sent look is off your camera, re-pick the walk keys so you keep heading the same way",
            Toggle { on: true };
        SWAP_BACK: "Swap back",
            "Go back to the item you were holding after the second crystal",
            Toggle { on: true };
        FEEDBACK: "Feedback",
            "Say over the hotbar when you have no crystals or there is no spot for one",
            Toggle { on: true };
    }

    EscapeWeb / escape_web: Movement, Normal,
        "On a key press, washes away the cobwebs you are in with a water bucket from your hotbar, then scoops the water back up" {
        KEY: "Key",
            "Escapes once per press, with no screen open. The module stays on and waits for it",
            Key { default: Bound::Unbound };
        MODE: "Mode",
            "Bucket pours a water bucket on the webs, which does not work in the Nether",
            Enum<EscapeMode> { default: EscapeMode::Bucket };
        RESCOOP: "Rescoop",
            "Pick the water back up once the webs are gone",
            Toggle { on: true };
        ROTATE: "Rotate",
            "Legit turns your camera to the water. Silent turns only the look sent to the server. Snap sends the look at once",
            Enum<ThrowRotate> { default: ThrowRotate::Silent };
        TURN: "Turn speed",
            "Degrees per second the aim may travel, rolled fresh inside this range for every escape",
            Range { min: 90.0, max: 1800.0, low: 350.0, high: 500.0, decimals: 0, log: false } if ESCAPE_WEB_TURN;
        LOOK_BACK: "Look back",
            "Turn the camera back to where you were looking once you are out",
            Toggle { on: true } if ESCAPE_WEB_LEGIT;
        SWITCH: "Switch delay",
            "Milliseconds between switching to the bucket and pouring it, rolled fresh inside this range",
            Range { min: 0.0, max: 500.0, low: 0.0, high: 50.0, decimals: 0, log: false };
        BACK: "Swap back delay",
            "Milliseconds after the escape before the item you held comes back, rolled fresh inside this range",
            Range { min: 50.0, max: 1000.0, low: 50.0, high: 100.0, decimals: 0, log: false };
        SWAP_BACK: "Swap back",
            "Go back to the item you were holding once you are out",
            Toggle { on: true };
        FEEDBACK: "Feedback",
            "Say over the hotbar why a press did nothing",
            Toggle { on: true };
    }

    AutoClutch / auto_clutch: Movement, Normal,
        "Breaks a fall that would hurt with one item from your hotbar. Tried in this order: water, slime block, cobweb, wind charge, hay bale, bed" {
        WATER: "Water",
            "Pour a water bucket where you land. Not in the Nether",
            Toggle { on: true };
        RESCOOP: "Rescoop",
            "Pick the water back up once you have landed",
            Toggle { on: true } if Show::On(offset_of(auto_clutch::WATER.0));
        SLIME: "Slime block",
            "Land on a slime block, which bounces you up again unless you sneak",
            Toggle { on: true };
        WEB: "Cobweb",
            "Fall into a cobweb",
            Toggle { on: true };
        WIND: "Wind charge",
            "Throw a wind charge under you just before you land. It also works from your offhand",
            Toggle { on: true };
        HAY: "Hay bale",
            "Land on a hay bale, which leaves a fifth of the damage",
            Toggle { on: true };
        BED: "Bed",
            "Land on a bed, which leaves about half the damage and needs two free blocks",
            Toggle { on: true };
        MIN_DAMAGE: "Min damage",
            "Act when the fall would deal at least this much damage, 2 to a heart, before what your enchantments take off",
            Slider { min: 1.0, max: 20.0, value: 4.0, decimals: 0 };
        ROTATE: "Rotate",
            "Legit turns your camera to the landing. Silent turns only the look sent to the server. Snap sends the look at once",
            Enum<ThrowRotate> { default: ThrowRotate::Silent };
        TURN: "Turn speed",
            "Degrees per second the aim may travel, rolled fresh inside this range for every fall. A slow turn starts earlier",
            Range { min: 90.0, max: 1800.0, low: 700.0, high: 1100.0, decimals: 0, log: false } if AUTO_CLUTCH_TURN;
        SWITCH: "Switch delay",
            "Milliseconds between switching to the item and using it, rolled fresh inside this range. Cut short when the ground is too close",
            Range { min: 0.0, max: 500.0, low: 0.0, high: 50.0, decimals: 0, log: false };
        BACK: "Swap back delay",
            "Milliseconds after the clutch before the item you held comes back, rolled fresh inside this range",
            Range { min: 50.0, max: 1000.0, low: 50.0, high: 100.0, decimals: 0, log: false };
        SWAP_BACK: "Swap back",
            "Go back to the item you were holding afterwards",
            Toggle { on: true };
        FEEDBACK: "Feedback",
            "Say over the hotbar what it used, or that you have nothing to use",
            Toggle { on: true };
    }

    BoatFly / boat_fly: Movement, Blatant,
        "Flies the boat you steer where the keys point, with jump to climb and sprint to sink" {
        SPEED: "Speed",
            "Blocks per second along the keys, relative to where the camera faces",
            Slider { min: 1.0, max: 40.0, value: 10.0, decimals: 1 };
        VERTICAL: "Vertical speed",
            "Blocks per second up with jump",
            Slider { min: 0.0, max: 20.0, value: 6.0, decimals: 1 };
        SINK: "Drop speed",
            "Blocks per second down with sprint",
            Slider { min: 0.0, max: 40.0, value: 6.0, decimals: 1 };
        LOCK_YAW: "Lock yaw",
            "Turn the boat with the camera instead of with the left and right keys",
            Toggle { on: true };
        ANTI_KICK: "Anti kick",
            "While nothing is held up or down, sink for three ticks and climb back so the server does not count the boat as floating",
            Toggle { on: true };
        ANTI_KICK_DELAY: "Anti kick delay",
            "Ticks between sinks",
            Slider { min: 10.0, max: 70.0, value: 40.0, decimals: 0 } if Show::On(offset_of(boat_fly::ANTI_KICK.0));
        ANTI_KICK_DROP: "Anti kick drop",
            "Blocks each sink goes down. Raise it if a server still kicks you",
            Slider { min: 0.1, max: 3.0, value: 0.3, decimals: 1 } if Show::On(offset_of(boat_fly::ANTI_KICK.0));
    }

    Velocity / velocity: Movement, Blatant,
        "Ignores knockback, cobwebs and water drag" {
        KNOCKBACK: "Attack knockback",
            "Drop the motion the server sends when you are hit, which also covers wind charges, fishing rods and launch pads",
            Toggle { on: true };
        EXPLOSIONS: "Explosion knockback",
            "Drop the push from TNT, creepers, crystals and beds, which some servers also use for hits",
            Toggle { on: true };
        NO_WEB: "No web",
            "Walk and fall through cobwebs at full speed",
            Toggle { on: true };
        NO_WATER_DRAG: "No water drag",
            "Move through water at land speed, as three levels of Depth Strider would on the bottom",
            Toggle { on: false };
    }

    Pathfinder / pathfinder: Movement, Legit,
        "Settings for .goto and .follow routes; they apply whether this is on or off" {
        PARKOUR: "Parkour",
            "Let .goto and .follow plan sprint jumps across gaps",
            Toggle { on: true };
        HARD_PARKOUR: "Hard parkour",
            "With Parkour on, a wider jump search where the build has one; searches take longer",
            Toggle { on: false } if HARD_PARKOUR_SHOW;
        DIG: "Dig",
            "Let .goto and .follow break blocks where that is quicker than walking around",
            Toggle { on: false };
        PLACE: "Place",
            "Let .goto and .follow pillar up and bridge gaps with throwaway blocks you carry",
            Toggle { on: false };
        THROWAWAY: "Throwaway blocks",
            "Blocks a route may place; the first in this list that you carry is used",
            List { list: &super::pathfinder::THROWAWAY };
        TURN_SPEED: "Turn speed",
            "Degrees per second the camera turns toward where a route looks",
            Slider { min: 45.0, max: 900.0, value: 360.0, decimals: 0 };
        FOLLOW_DISTANCE: "Follow distance",
            "Blocks from the player's feet .follow stops at",
            Slider { min: 2.0, max: 16.0, value: 3.0, decimals: 0 };
        AVOID_HAZARDS: "Avoid hazards",
            "Keep every route out of and away from lava, fire, magma, cactus, berry bushes, wither roses and downward bubble columns",
            Toggle { on: true };
        MAX_FALL: "Max fall",
            "Longest drop a route takes onto dry ground; above 3 the fall hurts, drops into deep enough water are always allowed",
            Slider { min: 1.0, max: 20.0, value: 3.0, decimals: 0 };
    }

    AutoSell / auto_sell: Misc, Normal,
        "Types the sell command whenever a chosen item is in your inventory" {
        ITEMS: "Items",
            "Which items are sold whenever one turns up in your inventory",
            List { list: &super::items::LIST };
        COMMAND: "Command",
            "Sent once per sale, %s replaced with the item's id. A leading / is optional and stripped either way",
            Text { max_len: 128, default: "sellall inventory %s", expand: false, hint: "Type a command" };
    }

    AutoSign / auto_sign: Misc, Normal,
        "Remembers the first sign you write and puts the same text on every blank sign after it. Switch it off and on to write a new one" {
        BOTH: "Both sides",
            "Write the text on the back too. It right-clicks the sign a second time without aiming at it, which anti-cheat plugins may notice",
            Toggle { on: false };
        DELAY: "Delay",
            "Wait before the text is sent, as if it were being typed. Stay near the sign until then",
            Toggle { on: false };
        DELAY_TIME: "Delay time",
            "Milliseconds between a sign opening and its text being sent, rolled fresh inside this range",
            Range { min: 0.0, max: 5000.0, low: 800.0, high: 1600.0, decimals: 0, log: false } if AUTO_SIGN_DELAY;
    }

    InventoryTweaks / inventory_tweaks: Misc, Normal,
        "Steal, Store and Sort on chests and shulker boxes, middle-click sorting, shift-drag moves, anti-drop and auto-drop" {
        BUTTONS: "Buttons",
            "Show Steal, Store and Sort beside chest and shulker box screens",
            Toggle { on: true };
        AUTO: "Auto",
            "Steal or store everything the filters allow as soon as a chest or shulker box opens",
            Enum<AutoMove> { default: AutoMove::Off };
        STEAL_FILTER: "Steal filter",
            "Which stacks Steal takes: all of them, only the Steal items, or all but those",
            Enum<ItemFilter> { default: ItemFilter::All };
        STEAL_ITEMS: "Steal items",
            "The items Steal filter reads",
            List { list: &super::items::STEAL };
        STEAL_DROP: "Steal drops",
            "Steal throws each stack on the ground instead of taking it",
            Toggle { on: false };
        STORE_FILTER: "Store filter",
            "Which stacks Store puts away: all of them, only the Store items, or all but those",
            Enum<ItemFilter> { default: ItemFilter::All };
        STORE_ITEMS: "Store items",
            "The items Store filter reads",
            List { list: &super::items::STORE };
        DELAY: "Delay",
            "Milliseconds between two moves, rolled fresh inside this range. Applies to sorting too",
            Range { min: 0.0, max: 1000.0, low: 20.0, high: 70.0, decimals: 0, log: false };
        FIRST_DELAY: "First delay",
            "Milliseconds after Steal, Store or opening before the first stack moves",
            Slider { min: 0.0, max: 1000.0, value: 50.0, decimals: 0 };
        SORT: "Middle-click sort",
            "Middle-click a chest, a shulker box or your main inventory to stack and sort that part by item id. Off in creative, where middle click copies",
            Toggle { on: true };
        SORT_KEY: "Sort key",
            "Sort the part of a chest, a shulker box or your main inventory under the pointer. Over no part, sorts the chest or shulker box if one is open",
            Key { default: Bound::Unbound };
        SHIFT_DRAG: "Shift-drag move",
            "Hold Shift and drag with the left button to shift-click every stack the pointer passes over",
            Toggle { on: true };
        UNCAP_BUNDLE: "Uncap bundle scroll",
            "Scrolling over a bundle selects any stack in it, not only the ones its tooltip has room for",
            Toggle { on: true };
        NO_DROP_ITEMS: "Anti-drop items",
            "Items the drop keys and a click outside a screen will not throw. Not in the creative inventory",
            List { list: &super::items::NO_DROP };
        NO_DROP_FRAMES: "Anti-drop frames",
            "Also keep anti-drop items out of item frames and decorated pots",
            Toggle { on: true };
        NO_DROP_OVERRIDE: "Anti-drop override",
            "Hold to drop anti-drop items anyway",
            Key { default: Bound::Unbound };
        AUTO_DROP_ITEMS: "Auto-drop items",
            "Thrown out of your inventory every tick while no slot screen is open",
            List { list: &super::items::AUTO_DROP };
        AUTO_DROP_SKIP_HOTBAR: "Auto-drop skips hotbar",
            "Leave auto-drop items in the hotbar",
            Toggle { on: false };
        AUTO_DROP_SKIP_EQUIPPED: "Auto-drop skips armour",
            "Leave auto-drop items in the armour slots",
            Toggle { on: true };
        AUTO_DROP_ONLY_FULL: "Auto-drop full stacks",
            "Only throw a full stack",
            Toggle { on: false };
    }

    XCarry / xcarry: Misc, Blatant,
        "Keeps up to four stacks in your inventory's crafting grid by never telling the server the inventory closed" {
    }

    GamemodeNotifier / gamemode_notifier: Misc, Legit,
        "Says in chat when another player's gamemode changes" {
        SURVIVAL: "Survival",
            "Report changes to survival",
            Toggle { on: true };
        CREATIVE: "Creative",
            "Report changes to creative",
            Toggle { on: true };
        ADVENTURE: "Adventure",
            "Report changes to adventure",
            Toggle { on: true };
        SPECTATOR: "Spectator",
            "Report changes to spectator",
            Toggle { on: true };
    }

    CoordLogger / coord_logger: World, Legit,
        "Says where withers spawn, dragons die and end portals open. 26.2 and 26.3 servers send only the direction past 32 blocks; older ones may send the position" {
        WITHER: "Wither spawns",
            "Report a wither spawning",
            Toggle { on: true };
        DRAGON: "Dragon deaths",
            "Report an ender dragon dying",
            Toggle { on: true };
        END_PORTAL: "End portals",
            "Report an end portal opening",
            Toggle { on: true };
        LINE: "Draw direction",
            "Draw a line toward an event the server gave only a direction for",
            Toggle { on: true };
        LINE_SECONDS: "Line seconds",
            "How long the direction line stays",
            Slider { min: 5.0, max: 600.0, value: 60.0, decimals: 0 } if COORD_LOGGER_LINE;
    }

    Special / special: Misc, Legit,
        "Cuts a typed phrase out of chat lines, formatting codes ignored" {
        PHRASE: "Phrase",
            "Cut out of every chat line, wherever it appears",
            Text { max_len: 64, default: "", expand: true, hint: "Type a phrase" };
    }

    NameProtect / name_protect: Misc, Legit,
        "Shows another name in place of yours on your own screen. Other players still see your real one" {
        NAME: "Name",
            "Shown in place of your name. Empty shows Player",
            Text { max_len: 32, default: "Me", expand: false, hint: "Player" };
        OTHERS: "Protect others",
            "Replace other players' names too",
            Toggle { on: false };
        OTHER_NAME: "Other name",
            "Shown in place of other players' names. Empty shows Player",
            Text { max_len: 32, default: "Player", expand: false, hint: "Player" } if NAME_PROTECT_OTHERS;
        NUMBERED: "Numbered",
            "Put a number after each player's replacement name, the same one until you disconnect, to tell them apart",
            Toggle { on: true } if NAME_PROTECT_OTHERS;
        SKIP_FRIENDS: "Skip friends",
            "Leave the names of players on the friend list alone",
            Toggle { on: false } if NAME_PROTECT_OTHERS;
        CHAT: "Chat",
            "Replace names in chat lines as they arrive. Lines already in chat do not change",
            Toggle { on: true };
        TAB_LIST: "Tab list",
            "Replace names in the player list",
            Toggle { on: true };
        NAMETAGS: "Nametags",
            "Replace the names above players and on LogoutSpots",
            Toggle { on: true };
        SCREEN: "Scoreboard and titles",
            "Replace names in the sidebar, titles, the action bar and boss bars",
            Toggle { on: true };
    }

    Commands / commands: Misc, Legit,
        "Runs chat lines that start with the prefix as client commands instead of sending them" {
        PREFIX: "Prefix",
            "What a line starts with to be run here rather than sent. Never /",
            Text { max_len: 4, default: ".", expand: false, hint: "." };
        DROP_SPEED: "Drop speed",
            "Stacks .drop throws each tick. 1 is the slowest; more is faster than a hand",
            Slider { min: 1.0, max: 45.0, value: 1.0, decimals: 0 };
    }

    RadialMenu / radial_menu: Misc, Legit,
        "Hold a key for a pie of six modules, move the mouse toward one and let go to toggle it" {
        KEY: "Key",
            "Hold to open the menu. Your camera stays still while it is up. Let go in the middle to cancel",
            Key { default: Bound::Unbound };
        ANIMATE: "Animate",
            "Ease the menu in and out and the slices as you move over them. Off changes them at once",
            Toggle { on: true };
    }

    LoginManager / login_manager: Misc, Legit,
        "Saves your /login password for each server and account, and sends it with .login" {
        AUTO: "Auto login",
            "Log in by itself, once per join, when the server's chat contains the prompt",
            Toggle { on: false };
        PROMPT: "Prompt",
            "The text in the server's chat that Auto login answers",
            Text { max_len: 64, default: "/login", expand: false, hint: "/login" };
    }

    BetterTooltips / better_tooltips: Misc, Legit,
        "Adds previews and extra rows to item tooltips" {
        DISPLAY_WHEN: "Display when",
            "Keybind shows previews only while the preview key is held, Always shows them on every tooltip",
            Enum<DisplayWhen> { default: BETTER_TOOLTIPS_DISPLAY };
        PREVIEW_KEY: "Preview key",
            "Hold this over an item to see its preview",
            Key { default: Bound::Key(KeyCode::AltLeft) } if BETTER_TOOLTIPS_KEYBIND;
        CONTAINERS: "Containers",
            "Preview a shulker box's or other container item's contents as a grid of slots",
            Toggle { on: true };
        COMPACT_CONTAINERS: "Compact containers",
            "List a container's contents merged by item, most first, instead of slot by slot",
            Toggle { on: true };
        BOOKS: "Books",
            "Preview the first page of a book",
            Toggle { on: true };
        BANNERS: "Banners",
            "Preview a banner, a patterned shield or a banner pattern's design, enlarged",
            Toggle { on: true };
        MAPS: "Maps",
            "Preview a map's picture, once the server has sent it",
            Toggle { on: true };
        MAP_SCALE: "Map scale",
            "Size of the map preview: 1 is 128 GUI pixels, the size of a map held in hand",
            Slider { min: 0.25, max: 2.0, value: 1.0, decimals: 2 } if BETTER_TOOLTIPS_MAPS;
        BUCKETS: "Buckets",
            "Show a bucketed mob's variant, size, age and health",
            Toggle { on: true };
        STATUS_EFFECTS: "Status effects",
            "List the effects a food or a suspicious stew gives, with their chance",
            Toggle { on: true };
        FOOD_VALUES: "Food values",
            "Show a food's hunger and saturation as rows of icons at the bottom of its tooltip, as AppleSkin does",
            Toggle { on: true };
        SHOW_HIDDEN_TOOLTIP: "Show hidden tooltip",
            "Show the tooltip of an item whose tooltip the server hid",
            Toggle { on: false };
        SHOW_HIDDEN_COMPONENTS: "Show hidden components",
            "Show the rows the server hid, such as enchantments, lore and attributes",
            Toggle { on: false };
    }

    BetterChat / better_chat: Misc, Legit,
        "Merges repeated chat messages, shows when they came in, keeps more of them, and filters or highlights them" {
        COMPACT: "Compact chat",
            "Merge a message that repeats a recent one into a single line with a count, such as (x3)",
            Toggle { on: true };
        DEPTH: "Depth",
            "How many recent messages a new one is compared with",
            Slider { min: 1.0, max: 100.0, value: 20.0, decimals: 0 } if BETTER_CHAT_COMPACT;
        TIMESTAMPS: "Timestamps",
            "Show the time a message came in, in front of it",
            Toggle { on: false };
        SECONDS: "Show seconds",
            "Add the seconds to the time",
            Toggle { on: false } if BETTER_CHAT_STAMPS;
        LONGER_HISTORY: "Longer history",
            "Keep more than the 100 messages and lines of vanilla's chat",
            Toggle { on: true };
        EXTRA_LINES: "Extra lines",
            "How many messages and lines to keep on top of the 100",
            Slider { min: 0.0, max: 1000.0, value: 1000.0, decimals: 0 } if BETTER_CHAT_LONGER;
        KEEP_HISTORY: "Keep history",
            "Keep the messages when you disconnect or change servers. Their buttons that run commands stop working",
            Toggle { on: true };
        ANTI_CLEAR: "Anti-clear",
            "Stop servers from clearing chat with empty lines, by showing one where they send many",
            Toggle { on: true };
        FILTER: "Filter",
            "Hide messages that contain any of your filter words",
            Toggle { on: false };
        FILTER_WORDS: "Filter words",
            "One per line, upper or lower case alike. * stands for any run of characters, such as buy*now",
            Text { max_len: 4096, default: "", expand: true, hint: "One entry per line" } if BETTER_CHAT_FILTER;
        MENTIONS: "Mentions",
            "Tint other players' messages that mention you",
            Toggle { on: false };
        MENTION_TEXT: "Mention text",
            "The word or words to look for. Follows your username until you type something else; clear it to follow again",
            Text { max_len: 64, default: "", expand: false, hint: "Your username" } if BETTER_CHAT_MENTIONS;
        MENTION_SOUND: "Mention sound",
            "Play the XP orb sound when a message mentions you, at most once a second",
            Toggle { on: false } if BETTER_CHAT_MENTIONS;
    }

    Spam / spam: Misc, Blatant,
        "Sends a message over and over, a delay apart, with random text around it if you like" {
        MESSAGE: "Message",
            "Sent every time. A leading / runs it as a command",
            Text { max_len: 256, default: "", expand: true, hint: "Type a message" };
        DELAY: "Delay",
            "Ticks between messages, 20 to a second, rolled fresh inside this range. Under 20 for long gets you kicked, and a lagging server needs more",
            Range { min: 1.0, max: 1200.0, low: 40.0, high: 80.0, decimals: 0, log: true };
        PREFIX: "Prefix",
            "Put random letters and digits and a space before the message. Skipped for a command",
            Toggle { on: false };
        PREFIX_LENGTH: "Prefix length",
            "How many random characters go in front, rolled inside this range",
            Range { min: 1.0, max: 16.0, low: 4.0, high: 8.0, decimals: 0, log: false };
        SUFFIX: "Suffix",
            "Put a space and random letters and digits after the message",
            Toggle { on: false };
        SUFFIX_LENGTH: "Suffix length",
            "How many random characters go after, rolled inside this range",
            Range { min: 1.0, max: 16.0, low: 4.0, high: 8.0, decimals: 0, log: false };
    }

    MassTpa / mass_tpa: Misc, Blatant,
        "Sends a command such as /tpa with each online player's name, one at a time" {
        COMMAND: "Command",
            "Sent as /<command> <name>. Works with tpa, tpahere, tpask, msg and other commands that take a name last",
            Text { max_len: 128, default: "tpa", expand: false, hint: "tpa" };
        MODE: "Mode",
            "Where names come from. Completion asks the server what it completes after the command; Auto uses that, else the tab list; Custom sends the lines you type",
            Enum<TpaSource> { default: TpaSource::Auto };
        CUSTOM: "Custom list",
            "One per line. Each line is sent after the command as it is, spaces included",
            Text { max_len: 65536, default: "", expand: true, hint: "One name per line" } if MASS_TPA_CUSTOM;
        DELAY: "Delay",
            "Seconds between commands. One a second is the most a vanilla server takes without kicking; plugins may add their own cooldown",
            Slider { min: 1.0, max: 60.0, value: 3.0, decimals: 1 };
        SKIP_FRIENDS: "Skip friends",
            "Leave out players on your friends list",
            Toggle { on: true };
        LOOP: "Loop",
            "Start over when everyone has been asked, instead of turning off",
            Toggle { on: false };
        ONLY_NEW: "Only new joins",
            "Only ask players who join after you turn this on, and keep waiting for more",
            Toggle { on: false } if MASS_TPA_NAMED;
        RANDOM: "Random order",
            "Pick the next player at random instead of in list order",
            Toggle { on: false };
        REMEMBER: "Remember recents",
            "Skip anyone asked within Remember time, even after turning the module off and on",
            Toggle { on: true };
        REMEMBER_TIME: "Remember time",
            "Seconds a player stays skipped after being asked",
            Slider { min: 10.0, max: 3600.0, value: 300.0, decimals: 0 } if Show::On(offset_of(mass_tpa::REMEMBER.0));
        CLEAR: "Clear recents",
            "Forget everyone asked, so the next pass starts from the top",
            Button { text: "Clear", key: "clear_recents" };
    }

    MessageAura / message_aura: Misc, Blatant,
        "Sends a command such as /msg with a message to each player who comes into range" {
        COMMAND: "Command",
            "Sent as /<command> <name> <message>. Works with msg, w and other commands that take a name first",
            Text { max_len: 128, default: "msg", expand: false, hint: "msg" };
        MESSAGE: "Message",
            "The text after the name. Nothing is sent while it is empty",
            Text { max_len: 200, default: "", expand: true, hint: "Type a message" };
        DELAY: "Delay",
            "Seconds between lines. One a second is the most a vanilla server takes without kicking",
            Slider { min: 1.0, max: 60.0, value: 3.0, decimals: 1 };
        SKIP_FRIENDS: "Skip friends",
            "Leave out players on your friends list",
            Toggle { on: true };
        ONCE: "Once per player",
            "Message each player once until the module is switched off and on again",
            Toggle { on: true };
    }

    AutoClicker / auto_clicker: Misc, Normal,
        "Clicks or holds the mouse buttons for you" {
        LEFT: "Left",
            "Click presses the left button again and again. Hold keeps it down, which mines but on PC does not attack",
            Enum<ClickMode> { default: ClickMode::None };
        LEFT_DELAY: "Left delay",
            "Milliseconds between left clicks, rolled fresh inside this range and rounded to whole ticks of 50",
            Range { min: 50.0, max: 5000.0, low: 100.0, high: 200.0, decimals: 0, log: true } if AUTO_CLICKER_LEFT;
        RIGHT: "Right",
            "Click presses the right button again and again. Hold keeps it down, which eats, draws a bow and keeps placing",
            Enum<ClickMode> { default: ClickMode::None };
        RIGHT_DELAY: "Right delay",
            "Milliseconds between right clicks, rolled fresh inside this range and rounded to whole ticks of 50",
            Range { min: 50.0, max: 5000.0, low: 100.0, high: 200.0, decimals: 0, log: true } if AUTO_CLICKER_RIGHT;
        DISABLE_IN_UI: "Disable in UI",
            "Stop while a screen is open, such as chat or your inventory. Off, it goes on clicking the world behind the screen",
            Toggle { on: true };
    }

    FastUse / fast_use: Misc, Blatant,
        "Repeats a held right click faster, to throw or place many of an item quickly" {
        FILTER: "Items",
            "Which held items repeat faster: all of them, only the listed ones, or all but those",
            Enum<ItemFilter> { default: ItemFilter::All };
        ITEMS: "Item list",
            "The items the Items setting reads",
            List { list: &super::items::FAST_USE } if FAST_USE_LISTED;
        BLOCKS: "Blocks",
            "Count every block as listed",
            Toggle { on: false } if FAST_USE_LISTED;
        DELAY: "Delay",
            "Ticks between uses while right click is held. Vanilla is 4, and 1 is a use every tick",
            Slider { min: 1.0, max: 4.0, value: 1.0, decimals: 0 };
    }

    AntiAfk / anti_afk: Misc, Normal,
        "Does small things at random times while you are away, so the server does not kick you for idling" {
        EVERY: "Every",
            "Seconds between actions, rolled fresh inside this range. The shortest idle kick a vanilla server can set is 60",
            Range { min: 5.0, max: 300.0, low: 30.0, high: 50.0, decimals: 0, log: false };
        JUMP: "Jump",
            "One of the actions. Not while flying",
            Toggle { on: true };
        SWING: "Swing",
            "One of the actions: swings your hand",
            Toggle { on: true };
        SNEAK: "Sneak",
            "One of the actions: sneaks for a moment. Not while flying or riding",
            Toggle { on: true };
        SPIN: "Spin",
            "Turn around at random speeds with random stops. Only others see it, your camera stays. Vanilla servers do not count turning, some plugins may. Waits while AutoClicker is on",
            Toggle { on: true };
        SPIN_SPEED: "Spin speed",
            "Degrees a second, rolled fresh inside this range for each turn",
            Range { min: 10.0, max: 360.0, low: 40.0, high: 160.0, decimals: 0, log: false } if ANTI_AFK_SPIN;
        LEAVE: "Leave on danger",
            "Disconnect when you are in danger and have not touched the controls for 30 seconds. Turns the module off, so you can rejoin",
            Toggle { on: false };
        LEAVE_HEALTH: "Leave below health",
            "Disconnect below this many half hearts. 0 turns this check off",
            Slider { min: 0.0, max: 20.0, value: 10.0, decimals: 0 } if ANTI_AFK_LEAVE;
        LEAVE_DAMAGE: "Leave on damage",
            "Disconnect as soon as you lose any health",
            Toggle { on: false } if ANTI_AFK_LEAVE;
        LEAVE_PLAYERS: "Leave on players",
            "Disconnect when a player who is not on your friends list is near",
            Toggle { on: false } if ANTI_AFK_LEAVE;
        LEAVE_RANGE: "Player distance",
            "Blocks. The server decides how far away you see players at all",
            Slider { min: 4.0, max: 128.0, value: 32.0, decimals: 0 } if ANTI_AFK_PLAYERS;
        SUMMARY: "Summary",
            "When you come back after 30 seconds or more, say in chat how long you were away, the damage you took, who whispered and who was near",
            Toggle { on: false };
    }

    AutoEat / auto_eat: Misc, Normal,
        "Eats the best food in your hotbar or offhand when health or hunger is low" {
        WHEN: "When",
            "Which test starts a meal: either, both, only health or only hunger",
            Enum<EatWhen> { default: EatWhen::Any };
        HEALTH: "Health",
            "Eat at or below this many health points, 2 to a heart",
            Slider { min: 1.0, max: 20.0, value: 10.0, decimals: 0 };
        HUNGER: "Hunger",
            "Eat at or below this food level, 20 being a full bar",
            Slider { min: 1.0, max: 19.0, value: 16.0, decimals: 0 };
        GOLDEN_APPLES: "Golden apples",
            "Eat golden apples too, which can be eaten at a full bar",
            Toggle { on: true };
        ENCHANTED_APPLES: "Enchanted golden apples",
            "Eat enchanted golden apples too",
            Toggle { on: false };
    }

    Speed / speed: Movement, Blatant, "Modifies your movement speed" {
        SPEED: "Speed",
            "Blocks per second",
            Slider { min: 0.0, max: 20.0, value: 5.6, decimals: 1 };
        IN_LIQUIDS: "In liquids",
            "Toggle to apply while in water or lava",
            Toggle { on: false };
        ONLY_ON_GROUND: "Only on ground",
            "Only apply while standing on a block",
            Toggle { on: false };
        WHEN_SNEAKING: "When sneaking",
            "Apply while sneaking too, slowed by the same amount as walking is",
            Toggle { on: true };
    }

    ClientSpoof / client_spoof: Misc, Normal,
        "Changes the client name servers see, and fakes loading their resource packs" {
        BRAND: "Brand",
            "The client name sent to the server as you join, such as vanilla or fabric. Empty sends vanilla. Changes apply on the next join",
            Text { max_len: 60, default: "vanilla", expand: false, hint: "vanilla" };
        FAKE_PACKS: "Fake resource packs",
            "Tell the server its resource packs loaded, without loading or asking about them",
            Toggle { on: true };
        LOAD_TIME: "Load time",
            "Milliseconds a pack seems to take to load, rolled inside this range for each one. 0 is instant",
            Range { min: 0.0, max: 15000.0, low: 2500.0, high: 4000.0, decimals: 0, log: false } if CLIENT_SPOOF_PACKS;
        SCALE: "Scale by size",
            "Shorten the load time for packs smaller than Full size. Asks the pack's host how big it is, without downloading it",
            Toggle { on: true } if CLIENT_SPOOF_PACKS;
        FULL_SIZE: "Full size",
            "Megabytes that take the whole load time. At 50, a 10 MB pack takes a fifth of it. Vanilla refuses packs over 250",
            Slider { min: 1.0, max: 250.0, value: 50.0, decimals: 0 } if CLIENT_SPOOF_SCALE;
    }

    UiUtils / ui_utils: Misc, Blatant,
        "UI-Utils' container buttons: close or de-sync a screen without the server agreeing, hold back or drop click packets, save a screen and forge clicks" {
        RESTORE_KEY: "Restore GUI key",
            "Reopens the screen kept by Save GUI, with no screen open",
            Key { default: Bound::Key(KeyCode::KeyV) };
        BYPASS_PACK: "Bypass resource pack",
            "Answer a required server resource pack as accepted and loaded without downloading it",
            Toggle { on: false };
        FORCE_DENY: "Force deny",
            "Bypass optional resource packs too, not only required ones",
            Toggle { on: false } if UI_UTILS_BYPASS;
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_point_at_their_rows() {
        let name = |i: u16| SETTINGS[i as usize].name;
        assert_eq!(name(trigger_bot::REQUIRE_WEAPON.0), "Require weapon");
        assert_eq!(name(aim_assist::IGNORE_WALLS.0), "Ignore walls");
        assert_eq!(name(auto_mace::WALLS.0), "Through walls");
        assert_eq!(name(auto_totem::DELAY.0), "Delay");
        assert_eq!(name(xray::RANGE.0), "Range");
        assert_eq!(name(nametags::DISTANCE.0), "Distance");
        assert_eq!(name(freecam::SPRINT_SPEED.0), "Sprint speed");
        assert_eq!(name(flight::FOR.0), "Anti kick for");
        assert_eq!(name(special::PHRASE.0), "Phrase");
        assert_eq!(name(auto_sell::COMMAND.0), "Command");
        assert_eq!(name(spam::SUFFIX_LENGTH.0), "Suffix length");
        assert_eq!(name(vclip::DISTANCE.0), "Distance");
        assert_eq!(name(commands::PREFIX.0), "Prefix");
        assert_eq!(name(better_tooltips::FOOD_VALUES.0), "Food values");
        for m in &MODULES {
            assert!(std::ptr::eq(module(m.id), m));
        }
    }

    #[test]
    fn log_sliders_start_above_zero() {
        for &slot in LOG_SLIDERS {
            let def = &SETTINGS[slot as usize];
            match def.kind {
                Kind::Slider { min, .. } => assert!(min > 0.0, "{} has min {min}", def.name),
                _ => panic!("{} is in LOG_SLIDERS but is not a slider", def.name),
            }
        }
    }
}
