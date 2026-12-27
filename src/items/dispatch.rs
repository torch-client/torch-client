use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, PoisonError, RwLock};

use azalea_inventory::components::CustomModelData;

use bevy::math::Mat4;

use super::icons::{Dispatch, parse_transformation};
use super::json::Json;
use super::model::{asset_id, strip_namespace};
use crate::util::identifier;
use crate::util::mth::positive_modulo;

#[derive(Clone, Debug)]
pub struct CustomData {
    data: CustomModelData,
    hash: u64,
    colors: Option<u64>,
}

impl PartialEq for CustomData {
    fn eq(&self, other: &CustomData) -> bool {
        self.hash == other.hash
    }
}

impl CustomData {
    pub fn new(data: CustomModelData) -> Arc<CustomData> {
        let mut hasher = std::hash::DefaultHasher::new();
        data.floats.len().hash(&mut hasher);
        data.floats
            .iter()
            .for_each(|f| f.to_bits().hash(&mut hasher));
        data.flags.hash(&mut hasher);
        data.strings.hash(&mut hasher);
        data.colors.hash(&mut hasher);
        let colors = (!data.colors.is_empty()).then(|| {
            let mut hasher = std::hash::DefaultHasher::new();
            data.colors.hash(&mut hasher);
            hasher.finish()
        });
        Arc::new(CustomData {
            hash: hasher.finish(),
            colors,
            data,
        })
    }

    pub fn of(data: &azalea_inventory::ItemStackData) -> Option<Arc<CustomData>> {
        super::component::<CustomModelData>(data).map(|c| CustomData::new(c.into_owned()))
    }

    pub fn of_codec(tag: &simdnbt::owned::NbtCompound) -> Arc<CustomData> {
        use simdnbt::owned::{NbtList, NbtTag};
        CustomData::new(CustomModelData {
            floats: match tag.get("floats") {
                Some(NbtTag::List(NbtList::Float(v))) => v.clone(),
                Some(NbtTag::List(NbtList::Double(v))) => v.iter().map(|&f| f as f32).collect(),
                _ => Vec::new(),
            },
            flags: match tag.get("flags") {
                Some(NbtTag::List(NbtList::Byte(v))) => v.iter().map(|&b| b != 0).collect(),
                Some(NbtTag::ByteArray(v)) => v.iter().map(|&b| b != 0).collect(),
                _ => Vec::new(),
            },
            strings: match tag.get("strings") {
                Some(NbtTag::List(NbtList::String(v))) => v.iter().map(|s| s.to_string()).collect(),
                _ => Vec::new(),
            },
            colors: match tag.get("colors") {
                Some(NbtTag::List(NbtList::Int(v))) => v.clone(),
                Some(NbtTag::IntArray(v)) => v.clone(),
                _ => Vec::new(),
            },
        })
    }

    pub fn color(&self, index: usize) -> Option<i32> {
        self.data.colors.get(index).copied()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ItemUse<'a> {
    pub using: bool,
    pub use_ticks: f32,
    pub charge: ChargeType,
    pub trim: u8,
    pub has_lodestone: bool,
    pub lodestone: Option<[i32; 3]>,
    pub bundle_selected: bool,
    pub broken: bool,
    pub fishing_cast: bool,
    pub use_max: i32,
    pub quick_charge: u8,
    pub block_state: u8,
    pub owner: Option<Owner>,
    pub selected: bool,
    pub dye: Option<u32>,
    pub custom: Option<&'a Arc<CustomData>>,
    pub painting: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Owner {
    pub pos: [f64; 3],
    pub yaw: f32,
    pub local: bool,
    pub seed: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ChargeType {
    #[default]
    None,
    Arrow,
    Rocket,
}

impl ChargeType {
    fn name(self) -> &'static str {
        match self {
            ChargeType::None => "none",
            ChargeType::Arrow => "arrow",
            ChargeType::Rocket => "rocket",
        }
    }
}

impl ItemUse<'_> {
    pub const NONE: ItemUse<'static> = ItemUse {
        using: false,
        use_ticks: 0.0,
        charge: ChargeType::None,
        trim: 0,
        has_lodestone: false,
        lodestone: None,
        bundle_selected: false,
        broken: false,
        fishing_cast: false,
        use_max: 0,
        quick_charge: 0,
        block_state: 0,
        owner: None,
        selected: false,
        dye: None,
        custom: None,
        painting: None,
    };

    fn use_duration(&self) -> f32 {
        self.use_ticks.floor()
    }

    fn use_remaining(&self) -> Option<f32> {
        (self.use_max > 0).then(|| self.use_max as f32 - self.use_duration())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ItemState {
    use_: ItemUse<'static>,
    custom: Option<Arc<CustomData>>,
    painting: Option<Box<str>>,
    pub world: ItemWorld,
}

impl ItemState {
    pub fn of(use_: &ItemUse, world: &ItemWorld) -> ItemState {
        let ItemUse {
            using,
            use_ticks,
            charge,
            trim,
            has_lodestone,
            lodestone,
            bundle_selected,
            broken,
            fishing_cast,
            use_max,
            quick_charge,
            block_state,
            owner,
            selected,
            dye,
            custom,
            painting,
        } = *use_;
        ItemState {
            use_: ItemUse {
                using,
                use_ticks,
                charge,
                trim,
                has_lodestone,
                lodestone,
                bundle_selected,
                broken,
                fishing_cast,
                use_max,
                quick_charge,
                block_state,
                owner,
                selected,
                dye,
                custom: None,
                painting: None,
            },
            custom: custom.cloned(),
            painting: painting.map(Box::from),
            world: *world,
        }
    }

    pub fn use_(&self) -> ItemUse<'_> {
        ItemUse {
            custom: self.custom.as_ref(),
            painting: self.painting.as_deref(),
            ..self.use_
        }
    }
}

#[rustfmt::skip]
pub const BLOCK_STATE_VALUES: [(&str, &str); 20] = [
    ("level", "0"), ("level", "1"), ("level", "2"), ("level", "3"), ("level", "4"),
    ("level", "5"), ("level", "6"), ("level", "7"), ("level", "8"), ("level", "9"),
    ("level", "10"), ("level", "11"), ("level", "12"), ("level", "13"), ("level", "14"),
    ("level", "15"), ("mode", "start"), ("mode", "log"), ("mode", "fail"), ("mode", "accept"),
];

pub fn block_state_index(property: &str, value: &str) -> u8 {
    BLOCK_STATE_VALUES
        .iter()
        .position(|&(p, v)| p == property && v == value)
        .map_or(0, |i| i as u8 + 1)
}

pub fn block_state_of(data: &azalea_inventory::ItemStackData) -> u8 {
    super::component::<azalea_inventory::components::BlockState>(data).map_or(0, |c| {
        c.properties
            .iter()
            .map(|(p, v)| block_state_index(p, v))
            .find(|&i| i != 0)
            .unwrap_or(0)
    })
}

pub fn block_state_of_codec(state: &simdnbt::owned::NbtCompound) -> u8 {
    state
        .iter()
        .filter_map(|(p, v)| Some(block_state_index(&p.to_str(), &v.string()?.to_str())))
        .find(|&i| i != 0)
        .unwrap_or(0)
}

pub const TRIM_MATERIALS: [&str; 11] = [
    "quartz",
    "iron",
    "netherite",
    "redstone",
    "copper",
    "gold",
    "emerald",
    "diamond",
    "lapis",
    "amethyst",
    "resin",
];

pub fn trim_index(path: &str) -> u8 {
    TRIM_MATERIALS
        .iter()
        .position(|m| *m == path)
        .map_or(0, |i| i as u8 + 1)
}

static TRIM_BY_ID: [AtomicU8; 64] = [const { AtomicU8::new(0) }; 64];

pub fn refresh_trims(registries: &azalea_core::registry_holder::RegistryHolder) {
    static KEY: std::sync::LazyLock<azalea::Identifier> =
        std::sync::LazyLock::new(|| azalea::Identifier::from("trim_material"));
    let names = registries.extra.get(&*KEY).map(|registry| &registry.map);
    for (id, slot) in TRIM_BY_ID.iter().enumerate() {
        let trim = names
            .and_then(|names| names.get_index(id))
            .filter(|(name, _)| name.namespace() == "minecraft")
            .map_or(0, |(name, _)| trim_index(name.path()));
        slot.store(trim, Ordering::Relaxed);
    }
}

pub fn trim_of(data: &azalea_inventory::ItemStackData) -> u8 {
    use azalea_registry::{DataRegistry, Holder};
    match super::component::<azalea_inventory::components::Trim>(data).as_deref() {
        Some(azalea_inventory::components::Trim {
            material: Holder::Reference(material),
            ..
        }) => TRIM_BY_ID
            .get(material.protocol_id() as usize)
            .map_or(0, |slot| slot.load(Ordering::Relaxed)),
        _ => 0,
    }
}

pub fn painting_name(id: &str) -> &str {
    match identifier::split(id) {
        (identifier::DEFAULT_NAMESPACE, path) => path,
        _ => id,
    }
}

static PAINTING_BY_ID: RwLock<Vec<Arc<str>>> = RwLock::new(Vec::new());

pub fn refresh_paintings(registries: &azalea_core::registry_holder::RegistryHolder) {
    static KEY: std::sync::LazyLock<azalea::Identifier> =
        std::sync::LazyLock::new(|| azalea::Identifier::from("painting_variant"));
    let names = registries.extra.get(&*KEY).map(|registry| &registry.map);
    let same = |known: &str, id: &azalea::Identifier| match id.namespace() {
        identifier::DEFAULT_NAMESPACE => known == id.path(),
        namespace => known.split_once(':') == Some((namespace, id.path())),
    };
    {
        let known = PAINTING_BY_ID
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        if known.len() == names.map_or(0, |names| names.len())
            && names.is_none_or(|names| {
                known
                    .iter()
                    .zip(names.keys())
                    .all(|(known, id)| same(known, id))
            })
        {
            return;
        }
    }
    let fresh: Vec<Arc<str>> = names
        .map(|names| {
            names
                .keys()
                .map(|id| Arc::from(painting_name(&id.to_string())))
                .collect()
        })
        .unwrap_or_default();
    *PAINTING_BY_ID
        .write()
        .unwrap_or_else(PoisonError::into_inner) = fresh;
}

pub fn painting_of(data: &azalea_inventory::ItemStackData) -> Option<Arc<str>> {
    use azalea_registry::{DataRegistry, Holder};
    match &super::component::<azalea_inventory::components::PaintingVariant>(data)?.variant {
        Holder::Reference(variant) => PAINTING_BY_ID
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(variant.protocol_id() as usize)
            .cloned(),
        Holder::Direct(_) => None,
    }
}

pub fn painting_of_codec(variant: &simdnbt::owned::NbtTag) -> Option<Arc<str>> {
    Some(Arc::from(painting_name(&variant.string()?.to_str())))
}

pub fn dye_of(data: &azalea_inventory::ItemStackData) -> Option<u32> {
    super::component::<azalea_inventory::components::DyedColor>(data)
        .map(|dyed| dye_of_codec(dyed.rgb))
}

pub fn dye_of_codec(rgb: i32) -> u32 {
    rgb as u32 & 0xFF_FFFF
}

pub fn lodestone_of(data: &azalea_inventory::ItemStackData) -> (bool, Option<[i32; 3]>) {
    let Some(tracker) = super::component::<azalea_inventory::components::LodestoneTracker>(data)
    else {
        return (false, None);
    };
    let target = tracker
        .target
        .as_ref()
        .filter(|at| crate::renderer::dimension::is_current_level(&at.dimension))
        .map(|at| [at.pos.x, at.pos.y, at.pos.z]);
    (true, target)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ItemWorld {
    pub spawn: Option<[i32; 3]>,
    pub death: Option<[i32; 3]>,
    pub level: &'static str,
    pub sun: f32,
    pub random: f32,
    pub needle: f32,
    pub spin: f32,
    pub daytime: f32,
    pub clock: f32,
    pub moon: f32,
    pub moon_wobble: f32,
}

#[derive(Clone, Copy, Debug, Default)]
struct Wobbler {
    rotation: f32,
    delta: f32,
}

impl Wobbler {
    fn update(&mut self, target: f32, factor: f32) -> f32 {
        let step = positive_modulo(target - self.rotation + 0.5, 1.0) - 0.5;
        self.delta += step * 0.1;
        self.delta *= factor;
        self.rotation = positive_modulo(self.rotation + self.delta, 1.0);
        self.rotation
    }
}

pub struct Needles {
    tick: Option<u64>,
    random: crate::util::javarandom::JavaRandom,
    needle: Wobbler,
    spin: Wobbler,
    daytime: Wobbler,
    clock: Wobbler,
    moon: Wobbler,
    world: ItemWorld,
}

impl Default for Needles {
    fn default() -> Self {
        Needles {
            tick: None,
            random: crate::util::javarandom::JavaRandom::new(0),
            needle: Wobbler::default(),
            spin: Wobbler::default(),
            daytime: Wobbler::default(),
            clock: Wobbler::default(),
            moon: Wobbler::default(),
            world: ItemWorld::default(),
        }
    }
}

impl Needles {
    #[allow(clippy::too_many_arguments, reason = "one parameter per level input")]
    pub fn step(
        &mut self,
        game_time: u64,
        yaw: f32,
        sun_angle: f32,
        moon_phase: usize,
        spawn: Option<[i32; 3]>,
        death: Option<[i32; 3]>,
        level: &'static str,
        runs: bool,
    ) -> ItemWorld {
        let sun = positive_modulo(sun_angle / std::f32::consts::TAU, 1.0);
        let moon = moon_phase as f32 / MOON_PHASE_COUNT;
        let toward = 0.5 - (positive_modulo(yaw / 360.0, 1.0) - 0.25);
        if !runs {
            self.world.needle = toward;
        }
        if self.tick != Some(game_time) {
            self.tick = Some(game_time);
            let random = self.random.next_f32();
            let clock_random = self.random.next_f32();
            self.world.random = random;
            if runs {
                self.world.needle = self.needle.update(toward, 0.8);
            }
            self.world.spin = self.spin.update(random, 0.8);
            self.world.daytime = self.daytime.update(sun, 0.9);
            self.world.clock = self.clock.update(clock_random, 0.9);
            self.world.moon_wobble = self.moon.update(moon, 0.9);
        }
        self.world.spawn = spawn;
        self.world.death = death;
        self.world.level = level;
        self.world.sun = sun;
        self.world.moon = moon;
        self.world
    }
}

const MOON_PHASE_COUNT: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum CondProp {
    UsingItem,
    HasLodestone,
    HasDye,
    HasSelectedItem,
    Broken,
    FishingRodCast,
    Selected,
    Custom(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum SelectProp {
    DisplayContext,
    ChargeType,
    TrimMaterial,
    ContextDimension,
    BlockState { property: &'static str },
    LocalTime(u16),
    Custom(usize),
    PaintingVariant,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
    None,
    Lodestone,
    Spawn,
    Recovery,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum TimeSource {
    Daytime,
    Random,
    MoonPhase,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum RangeProp {
    UseDuration { remaining: bool },
    UseCycle { period: f32 },
    CrossbowPull,
    Compass { target: Target, wobble: bool },
    Time { source: TimeSource, wobble: bool },
    Custom(usize),
}

pub(super) fn custom_index(node: &Json) -> Option<usize> {
    node.get("index")
        .map_or(Some(0), |index| usize::try_from(index.as_i32()?).ok())
}

fn property(node: &Json) -> &str {
    node.get("property")
        .and_then(Json::as_str)
        .map(strip_namespace)
        .unwrap_or("")
}

fn selects_painting(node: &Json) -> bool {
    property(node) == "component"
        && node
            .get("component")
            .and_then(Json::as_str)
            .map(painting_name)
            == Some("painting/variant")
}

fn wobble(node: &Json) -> bool {
    node.get("wobble").and_then(Json::as_bool).unwrap_or(true)
}

impl CondProp {
    fn of(node: &Json) -> Option<CondProp> {
        match property(node) {
            "using_item" => Some(CondProp::UsingItem),
            "bundle/has_selected_item" => Some(CondProp::HasSelectedItem),
            "broken" => Some(CondProp::Broken),
            "fishing_rod/cast" => Some(CondProp::FishingRodCast),
            "selected" => Some(CondProp::Selected),
            "custom_model_data" => custom_index(node).map(CondProp::Custom),
            "has_component" => match node
                .get("component")
                .and_then(Json::as_str)
                .map(strip_namespace)?
            {
                "lodestone_tracker" => Some(CondProp::HasLodestone),
                "dyed_color" => Some(CondProp::HasDye),
                _ => None,
            },
            _ => None,
        }
    }
}

impl SelectProp {
    fn of(node: &Json) -> Option<SelectProp> {
        match property(node) {
            "display_context" => Some(SelectProp::DisplayContext),
            "charge_type" => Some(SelectProp::ChargeType),
            "trim_material" => Some(SelectProp::TrimMaterial),
            "context_dimension" => Some(SelectProp::ContextDimension),
            "custom_model_data" => custom_index(node).map(SelectProp::Custom),
            "component" if selects_painting(node) => Some(SelectProp::PaintingVariant),
            "block_state" => {
                let name = node.get("block_state_property").and_then(Json::as_str)?;
                let &(property, _) = BLOCK_STATE_VALUES.iter().find(|(p, _)| *p == name)?;
                Some(SelectProp::BlockState { property })
            }
            "local_time" => {
                let field = |key: &str| node.get(key).and_then(Json::as_str);
                let index = super::local_time::intern(
                    field("pattern")?,
                    field("locale").unwrap_or(""),
                    field("time_zone"),
                )?;
                Some(SelectProp::LocalTime(index))
            }
            _ => None,
        }
    }
}

impl RangeProp {
    fn of(node: &Json) -> Option<RangeProp> {
        let field = |key: &str| node.get(key).and_then(Json::as_str).unwrap_or("");
        Some(match property(node) {
            "use_duration" => RangeProp::UseDuration {
                remaining: node
                    .get("remaining")
                    .and_then(Json::as_bool)
                    .unwrap_or(false),
            },
            "use_cycle" => RangeProp::UseCycle {
                period: match node.get("period") {
                    None => 1.0,
                    Some(period) => period.as_f32().filter(|p| *p > 0.0)?,
                },
            },
            "crossbow/pull" => RangeProp::CrossbowPull,
            "custom_model_data" => RangeProp::Custom(custom_index(node)?),
            "compass" => RangeProp::Compass {
                target: match field("target") {
                    "none" => Target::None,
                    "lodestone" => Target::Lodestone,
                    "spawn" => Target::Spawn,
                    "recovery" => Target::Recovery,
                    _ => return None,
                },
                wobble: wobble(node),
            },
            "time" => RangeProp::Time {
                source: match field("source") {
                    "daytime" => TimeSource::Daytime,
                    "random" => TimeSource::Random,
                    "moon_phase" => TimeSource::MoonPhase,
                    _ => return None,
                },
                wobble: wobble(node),
            },
            _ => return None,
        })
    }

    fn get(self, use_: &ItemUse, world: &ItemWorld) -> f32 {
        match self {
            RangeProp::UseDuration { .. } | RangeProp::UseCycle { .. } if !use_.using => 0.0,
            RangeProp::UseDuration { remaining: true } => use_.use_remaining().unwrap_or(f32::NAN),
            RangeProp::UseDuration { remaining: false } => use_.use_duration(),
            RangeProp::UseCycle { period } => use_.use_remaining().map_or(f32::NAN, |r| r % period),
            RangeProp::CrossbowPull if use_.charge != ChargeType::None || !use_.using => 0.0,
            RangeProp::CrossbowPull => {
                use_.use_duration() / crossbow_charge_ticks(use_.quick_charge)
            }
            RangeProp::Compass { target, wobble } => compass(target, wobble, use_, world),
            RangeProp::Time { source, wobble } => match (use_.owner, source, wobble) {
                (None, ..) => 0.0,
                (_, TimeSource::Daytime, true) => world.daytime,
                (_, TimeSource::Daytime, false) => world.sun,
                (_, TimeSource::Random, true) => world.clock,
                (_, TimeSource::Random, false) => world.random,
                (_, TimeSource::MoonPhase, true) => world.moon_wobble,
                (_, TimeSource::MoonPhase, false) => world.moon,
            },
            RangeProp::Custom(index) => use_
                .custom
                .and_then(|c| c.data.floats.get(index).copied())
                .unwrap_or(0.0),
        }
    }
}

use super::kinetic::crossbow_charge_ticks;

fn compass(target: Target, wobble: bool, use_: &ItemUse, world: &ItemWorld) -> f32 {
    let Some(owner) = use_.owner else {
        return 0.0;
    };
    let pos = match target {
        Target::None => None,
        Target::Lodestone => use_.lodestone,
        Target::Spawn => world.spawn,
        Target::Recovery => world.death.filter(|_| owner.local),
    };
    let [ox, oy, oz] = owner.pos;
    let centre = pos.map(|[x, y, z]| [x as f64 + 0.5, y as f64 + 0.5, z as f64 + 0.5]);
    let Some([cx, _, cz]) = centre.filter(|[cx, cy, cz]| {
        (cx - ox).powi(2) + (cy - oy).powi(2) + (cz - oz).powi(2) >= 9.999999747378752E-6
    }) else {
        let spin = if wobble { world.spin } else { world.random };
        let offset = owner.seed.wrapping_mul(1327217883) as f32 / 2.1474836E9;
        return positive_modulo(spin + offset, 1.0);
    };
    let angle = ((cz - oz).atan2(cx - ox) / 6.2831854820251465) as f32;
    let yaw01 = positive_modulo(owner.yaw / 360.0, 1.0);
    if owner.local {
        let needle = if wobble {
            world.needle
        } else {
            0.5 - (yaw01 - 0.25)
        };
        return positive_modulo(angle + needle, 1.0);
    }
    positive_modulo(0.5 - (yaw01 - 0.25 - angle), 1.0)
}

fn select_index(thresholds: &[f32], value: f32) -> Option<usize> {
    if value.is_nan() {
        return None;
    }
    let found = if thresholds.len() < 16 {
        thresholds
            .iter()
            .position(|&t| t > value)
            .unwrap_or(thresholds.len()) as isize
            - 1
    } else {
        let (mut low, mut high) = (0isize, thresholds.len() as isize - 1);
        let key_bits = value.to_bits() as i32;
        loop {
            if low > high {
                break low - 1;
            }
            let mid = (low + high) >> 1;
            let mid_val = thresholds[mid as usize];
            let mid_bits = mid_val.to_bits() as i32;
            if mid_val < value || (mid_val == value && mid_bits < key_bits) {
                low = mid + 1;
            } else if mid_val > value || mid_bits != key_bits {
                high = mid - 1;
            } else {
                break mid;
            }
        }
    };
    usize::try_from(found).ok()
}

type NodeId = u16;

const MAX_NODES: usize = NodeId::MAX as usize;

#[derive(Clone, Debug)]
enum Node {
    Leaf(u16),
    Cond {
        prop: CondProp,
        on_false: NodeId,
        on_true: NodeId,
    },
    Select {
        prop: SelectProp,
        cases: Box<[(Box<str>, NodeId)]>,
        fallback: NodeId,
    },
    Range {
        prop: RangeProp,
        scale: f32,
        thresholds: Box<[f32]>,
        entries: Box<[NodeId]>,
        fallback: NodeId,
    },
}

#[derive(Clone, Debug)]
pub struct Leaf {
    pub json: Json,
    pub transform: Mat4,
    pub icon: Option<Box<str>>,
    pub model: Option<Box<str>>,
    pub bundle_open: Option<(Box<str>, Box<str>)>,
    tinted: bool,
    dyed: bool,
    pub(super) layers: Box<[ModelTree]>,
    pub runtime: bool,
}

pub fn leaf_key(id: &str, index: u16, state: u64) -> String {
    let mut key = String::new();
    write_leaf_key(&mut key, id, index, state);
    key
}

pub fn write_leaf_key(key: &mut String, id: &str, index: u16, state: u64) {
    use std::fmt::Write;
    key.clear();
    let _ = match state {
        0 => write!(key, "{id}@{index}"),
        _ => write!(key, "{id}@{index}#{state:x}"),
    };
}

pub fn parse_leaf_key(key: &str) -> (&str, Option<u16>) {
    match key.split_once('@') {
        Some((id, leaf)) => (
            id,
            leaf.split('#').next().and_then(|leaf| leaf.parse().ok()),
        ),
        None => (key, None),
    }
}

pub struct Definition {
    pub tree: Arc<ModelTree>,
    pub swap: (f32, bool),
    pub plain: (u16, u64),
}

pub type Definitions = std::collections::HashMap<String, Definition>;

impl Definition {
    pub(super) fn compile(doc: &Json) -> Option<Definition> {
        let tree = Arc::new(ModelTree::compile(doc.get("model")?)?);
        let plain = tree.pick("gui", &ItemUse::NONE, &ItemWorld::default());
        Some(Definition {
            tree,
            swap: swap_animation(doc),
            plain,
        })
    }
}

pub(super) fn swap_animation(doc: &Json) -> (f32, bool) {
    (
        doc.get("swap_animation_scale")
            .and_then(Json::as_f32)
            .unwrap_or(1.0),
        doc.get("hand_animation_on_swap")
            .and_then(Json::as_bool)
            .unwrap_or(true),
    )
}

#[derive(Clone, Debug)]
pub struct ModelTree {
    nodes: Box<[Node]>,
    leaves: Box<[Leaf]>,
}

impl ModelTree {
    pub fn compile(root: &Json) -> Option<ModelTree> {
        let Some((tree, dynamic)) = ModelTree::under(root, Mat4::IDENTITY, 0, false) else {
            crate::log_warn_once!(
                "items",
                "an item definition has over {MAX_NODES} nodes; it draws one model"
            );
            return None;
        };
        dynamic.then_some(tree)
    }

    fn under(root: &Json, parent: Mat4, depth: u32, runtime: bool) -> Option<(ModelTree, bool)> {
        let mut builder = Builder {
            runtime,
            ..Builder::default()
        };
        builder.node(root, parent, depth);
        if builder.full {
            return None;
        }
        let tree = ModelTree {
            nodes: builder.nodes.into_boxed_slice(),
            leaves: builder.leaves.into_boxed_slice(),
        };
        Some((tree, builder.dynamic))
    }

    pub fn leaves(&self) -> &[Leaf] {
        &self.leaves
    }

    pub fn leaf(&self, index: u16) -> &Leaf {
        &self.leaves[index as usize]
    }

    pub fn pick(&self, ctx: &str, use_: &ItemUse, world: &ItemWorld) -> (u16, u64) {
        let index = self.eval(ctx, use_, world);
        let leaf = self.leaf(index);
        let tint = use_
            .custom
            .filter(|_| leaf.tinted)
            .and_then(|custom| custom.colors);
        let dye = use_.dye.filter(|_| leaf.dyed);
        if tint.is_none() && dye.is_none() && leaf.layers.is_empty() {
            return (index, 0);
        }
        let mut hasher = std::hash::DefaultHasher::new();
        (tint, dye).hash(&mut hasher);
        for layer in leaf.layers.iter() {
            layer.pick(ctx, use_, world).hash(&mut hasher);
        }
        (index, hasher.finish().max(1))
    }

    pub fn eval(&self, ctx: &str, use_: &ItemUse, world: &ItemWorld) -> u16 {
        let mut at = 0usize;
        loop {
            at = usize::from(match &self.nodes[at] {
                Node::Leaf(leaf) => return *leaf,
                Node::Cond {
                    prop,
                    on_false,
                    on_true,
                } => {
                    let holds = match prop {
                        CondProp::UsingItem => use_.using,
                        CondProp::HasLodestone => use_.has_lodestone,
                        CondProp::HasDye => use_.dye.is_some(),
                        CondProp::HasSelectedItem => use_.bundle_selected,
                        CondProp::Broken => use_.broken,
                        CondProp::FishingRodCast => use_.fishing_cast,
                        CondProp::Selected => use_.selected,
                        CondProp::Custom(index) => use_
                            .custom
                            .is_some_and(|c| c.data.flags.get(*index) == Some(&true)),
                    };
                    if holds { *on_true } else { *on_false }
                }
                Node::Select {
                    prop: SelectProp::LocalTime(format),
                    cases,
                    fallback,
                } => super::local_time::pick(*format, |value| {
                    cases
                        .iter()
                        .find(|(when, _)| **when == *value)
                        .map_or(*fallback, |(_, node)| *node)
                }),
                Node::Select {
                    prop,
                    cases,
                    fallback,
                } => {
                    let value = match prop {
                        SelectProp::DisplayContext => Some(ctx),
                        SelectProp::ChargeType => Some(use_.charge.name()),
                        SelectProp::TrimMaterial => TRIM_MATERIALS
                            .get((use_.trim as usize).wrapping_sub(1))
                            .copied(),
                        SelectProp::ContextDimension => {
                            Some(world.level).filter(|level| !level.is_empty())
                        }
                        SelectProp::BlockState { property } => BLOCK_STATE_VALUES
                            .get((use_.block_state as usize).wrapping_sub(1))
                            .filter(|&&(p, _)| p == *property)
                            .map(|&(_, value)| value),
                        SelectProp::Custom(index) => use_
                            .custom
                            .and_then(|c| c.data.strings.get(*index))
                            .map(String::as_str),
                        SelectProp::PaintingVariant => use_.painting,
                        SelectProp::LocalTime(_) => None,
                    };
                    value
                        .and_then(|value| cases.iter().find(|(when, _)| **when == *value))
                        .map_or(*fallback, |(_, node)| *node)
                }
                Node::Range {
                    prop,
                    scale,
                    thresholds,
                    entries,
                    fallback,
                } => match select_index(thresholds, prop.get(use_, world) * scale) {
                    Some(i) => entries[i],
                    None => *fallback,
                },
            });
        }
    }
}

#[derive(Default)]
struct Builder {
    nodes: Vec<Node>,
    leaves: Vec<Leaf>,
    dynamic: bool,
    runtime: bool,
    full: bool,
}

impl Builder {
    fn node(&mut self, node: &Json, parent: Mat4, depth: u32) -> NodeId {
        let Some(at) = self.push(Node::Leaf(0)) else {
            return 0;
        };
        let local = parent * parse_transformation(node);
        let child = |builder: &mut Builder, json: Option<&Json>| match json {
            Some(json) => builder.node(json, local, depth + 1),
            None => {
                let leaf = builder.leaf(&Json::Null, local);
                builder.push(Node::Leaf(leaf)).unwrap_or(0)
            }
        };
        let outer = self.runtime;
        self.runtime |= property(node) == "custom_model_data" || selects_painting(node);
        let compiled = if depth > MAX_DEPTH {
            None
        } else {
            match Dispatch::of(node) {
                Dispatch::Condition => CondProp::of(node).map(|prop| {
                    let on_false = child(self, node.get("on_false"));
                    let on_true = child(self, node.get("on_true"));
                    Node::Cond {
                        prop,
                        on_false,
                        on_true,
                    }
                }),
                Dispatch::Select => SelectProp::of(node).map(|prop| {
                    let mut cases: Vec<(Box<str>, NodeId)> = Vec::new();
                    let name = |when| match prop {
                        SelectProp::Custom(_) => when,
                        SelectProp::PaintingVariant => painting_name(when),
                        _ => strip_namespace(when),
                    };
                    for case in node.get("cases").map(Json::arr).unwrap_or_default() {
                        let target = child(self, case.get("model"));
                        let whens = match case.get("when") {
                            Some(Json::Arr(values)) => values.as_slice(),
                            Some(value) => std::slice::from_ref(value),
                            None => &[],
                        };
                        cases.extend(
                            whens
                                .iter()
                                .filter_map(Json::as_str)
                                .map(|when| (Box::from(name(when)), target)),
                        );
                    }
                    let fallback = child(self, node.get("fallback"));
                    Node::Select {
                        prop,
                        cases: cases.into_boxed_slice(),
                        fallback,
                    }
                }),
                Dispatch::RangeDispatch => RangeProp::of(node).map(|prop| {
                    let mut entries: Vec<(f32, Option<&Json>)> = node
                        .get("entries")
                        .map(Json::arr)
                        .unwrap_or_default()
                        .iter()
                        .filter_map(|e| Some((e.get("threshold")?.as_f32()?, e.get("model"))))
                        .collect();
                    entries.sort_by(|a, b| a.0.total_cmp(&b.0));
                    let thresholds = entries.iter().map(|e| e.0).collect();
                    let entries = entries.iter().map(|e| child(self, e.1)).collect();
                    let fallback = child(self, node.get("fallback"));
                    Node::Range {
                        prop,
                        scale: node.get("scale").and_then(Json::as_f32).unwrap_or(1.0),
                        thresholds,
                        entries,
                        fallback,
                    }
                }),
                _ => None,
            }
        };
        self.runtime = outer;
        self.nodes[usize::from(at)] = match compiled {
            Some(compiled) => {
                self.dynamic = true;
                compiled
            }
            None if depth <= MAX_DEPTH && layers_vary(node) => {
                let layers: Option<Box<[ModelTree]>> = node
                    .get("models")
                    .map(Json::arr)
                    .unwrap_or_default()
                    .iter()
                    .map(|layer| Some(ModelTree::under(layer, local, depth + 1, outer)?.0))
                    .collect();
                self.full |= layers.is_none();
                let leaf = self.leaf(node, parent);
                self.leaves[usize::from(leaf)].layers = layers.unwrap_or_default();
                self.dynamic = true;
                Node::Leaf(leaf)
            }
            None => Node::Leaf(self.leaf(node, parent)),
        };
        at
    }

    fn push(&mut self, node: Node) -> Option<NodeId> {
        if self.nodes.len() >= MAX_NODES {
            self.full = true;
            return None;
        }
        self.nodes.push(node);
        Some((self.nodes.len() - 1) as NodeId)
    }

    fn leaf(&mut self, json: &Json, transform: Mat4) -> u16 {
        let tinted = takes_tint(json, "custom_model_data");
        let dyed = takes_tint(json, "dye");
        self.dynamic |= tinted || dyed;
        let plain = Dispatch::of(json) == Dispatch::Model
            && !tinted
            && json.get("transformation").is_none()
            && transform == Mat4::IDENTITY;
        let model: Option<Box<str>> = plain
            .then(|| json.get("model").and_then(Json::as_str))
            .flatten()
            .map(|model| Box::from(asset_id(model)));
        let icon = model.clone().map(|model| {
            match json.get("tints").filter(|tints| !tints.arr().is_empty()) {
                Some(tints) => {
                    let mut hasher = std::hash::DefaultHasher::new();
                    format!("{tints:?}").hash(&mut hasher);
                    format!("{model}#{:016x}", hasher.finish()).into_boxed_str()
                }
                None => model,
            }
        });
        let bundle_open = bundle_open_layers(json);
        self.leaves.push(Leaf {
            json: json.clone(),
            transform,
            icon,
            model,
            bundle_open,
            tinted,
            dyed,
            layers: Box::default(),
            runtime: self.runtime,
        });
        (self.leaves.len() - 1) as u16
    }
}

pub(super) const MAX_DEPTH: u32 = 8;

fn layers_vary(node: &Json) -> bool {
    fn varies(node: &Json) -> bool {
        match Dispatch::of(node) {
            Dispatch::Condition => CondProp::of(node).is_some(),
            Dispatch::Select => SelectProp::of(node).is_some(),
            Dispatch::RangeDispatch => RangeProp::of(node).is_some(),
            _ => layers_vary(node),
        }
    }
    Dispatch::of(node) == Dispatch::Composite
        && node
            .get("models")
            .map(Json::arr)
            .unwrap_or_default()
            .iter()
            .any(varies)
}

fn takes_tint(node: &Json, kind: &str) -> bool {
    let list = |key: &str| node.get(key).map(Json::arr).unwrap_or_default();
    let under = |node: &Json, key: &str| node.get(key).is_some_and(|node| takes_tint(node, kind));
    list("tints")
        .iter()
        .any(|tint| tint.get("type").and_then(Json::as_str).map(strip_namespace) == Some(kind))
        || list("models").iter().any(|node| takes_tint(node, kind))
        || ["cases", "entries"]
            .iter()
            .any(|key| list(key).iter().any(|entry| under(entry, "model")))
        || ["fallback", "on_false", "on_true"]
            .iter()
            .any(|key| under(node, key))
}

fn bundle_open_layers(json: &Json) -> Option<(Box<str>, Box<str>)> {
    if Dispatch::of(json) != Dispatch::Composite {
        return None;
    }
    let models = json.get("models").map(Json::arr)?;
    let path = |node: Option<&Json>| {
        let node = node.filter(|n| Dispatch::of(n) == Dispatch::Model)?;
        Some(Box::from(asset_id(node.get("model")?.as_str()?)))
    };
    let at = models
        .iter()
        .position(|m| Dispatch::of(m) == Dispatch::Bundle)?;
    Some((
        path(models.get(at.checked_sub(1)?))?,
        path(models.get(at + 1))?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(src: &str) -> ModelTree {
        ModelTree::compile(&Json::parse(src).unwrap()).expect("dynamic tree")
    }

    fn icon(tree: &ModelTree, ctx: &str, use_: &ItemUse, world: &ItemWorld) -> String {
        tree.leaf(tree.eval(ctx, use_, world))
            .icon
            .as_deref()
            .unwrap_or("")
            .to_string()
    }

    #[test]
    fn a_bow_pulls_through_its_three_stages() {
        let bow = tree(
            r#"{"type":"minecraft:condition","property":"minecraft:using_item",
            "on_false":{"type":"minecraft:model","model":"minecraft:item/bow"},
            "on_true":{"type":"minecraft:range_dispatch","property":"minecraft:use_duration",
              "scale":0.05,"fallback":{"type":"minecraft:model","model":"minecraft:item/bow_pulling_0"},
              "entries":[{"threshold":0.65,"model":{"type":"minecraft:model","model":"minecraft:item/bow_pulling_1"}},
                         {"threshold":0.9,"model":{"type":"minecraft:model","model":"minecraft:item/bow_pulling_2"}}]}}"#,
        );
        let world = ItemWorld::default();
        let at = |ticks: f32| ItemUse {
            using: true,
            use_ticks: ticks,
            ..ItemUse::NONE
        };
        assert_eq!(icon(&bow, "gui", &ItemUse::NONE, &world), "item/bow");
        assert_eq!(icon(&bow, "gui", &at(5.0), &world), "item/bow_pulling_0");
        assert_eq!(icon(&bow, "gui", &at(13.0), &world), "item/bow_pulling_1");
        assert_eq!(icon(&bow, "gui", &at(18.0), &world), "item/bow_pulling_2");
    }

    #[test]
    fn a_brush_cycles_on_its_remaining_ticks() {
        let brush = tree(
            r#"{"type":"minecraft:range_dispatch","property":"minecraft:use_cycle","period":10.0,"scale":0.1,
            "fallback":{"type":"minecraft:model","model":"minecraft:item/brush"},
            "entries":[{"threshold":0.25,"model":{"type":"minecraft:model","model":"minecraft:item/brush_brushing_0"}},
                       {"threshold":0.5,"model":{"type":"minecraft:model","model":"minecraft:item/brush_brushing_1"}},
                       {"threshold":0.75,"model":{"type":"minecraft:model","model":"minecraft:item/brush_brushing_2"}}]}"#,
        );
        let world = ItemWorld::default();
        let at = |ticks: f32| ItemUse {
            using: true,
            use_ticks: ticks,
            use_max: 200,
            ..ItemUse::NONE
        };
        assert_eq!(icon(&brush, "gui", &ItemUse::NONE, &world), "item/brush");
        assert_eq!(
            icon(&brush, "gui", &at(3.5), &world),
            "item/brush_brushing_1"
        );
        assert_eq!(
            icon(&brush, "gui", &at(7.0), &world),
            "item/brush_brushing_0"
        );
        assert_eq!(icon(&brush, "gui", &at(8.0), &world), "item/brush");
        let unknown = ItemUse {
            use_max: 0,
            ..at(3.0)
        };
        assert_eq!(icon(&brush, "gui", &unknown, &world), "item/brush");
    }

    #[test]
    fn broken_and_cast_pick_their_models() {
        let elytra = tree(
            r#"{"type":"minecraft:condition","property":"minecraft:broken",
            "on_false":{"type":"minecraft:model","model":"minecraft:item/elytra"},
            "on_true":{"type":"minecraft:model","model":"minecraft:item/elytra_broken"}}"#,
        );
        let rod = tree(
            r#"{"type":"minecraft:condition","property":"minecraft:fishing_rod/cast",
            "on_false":{"type":"minecraft:model","model":"minecraft:item/fishing_rod"},
            "on_true":{"type":"minecraft:model","model":"minecraft:item/fishing_rod_cast"}}"#,
        );
        let world = ItemWorld::default();
        assert_eq!(
            icon(
                &elytra,
                "gui",
                &ItemUse {
                    broken: true,
                    ..ItemUse::NONE
                },
                &world
            ),
            "item/elytra_broken"
        );
        assert_eq!(icon(&elytra, "gui", &ItemUse::NONE, &world), "item/elytra");
        assert_eq!(
            icon(
                &rod,
                "gui",
                &ItemUse {
                    fishing_cast: true,
                    ..ItemUse::NONE
                },
                &world
            ),
            "item/fishing_rod_cast"
        );
    }

    #[test]
    fn a_trim_select_matches_its_material() {
        let armour = tree(
            r#"{"type":"minecraft:select","property":"minecraft:trim_material",
            "cases":[{"when":"minecraft:quartz","model":{"type":"minecraft:model","model":"minecraft:item/x_quartz_trim"}}],
            "fallback":{"type":"minecraft:model","model":"minecraft:item/x"}}"#,
        );
        let world = ItemWorld::default();
        let quartz = ItemUse {
            trim: trim_index("quartz"),
            ..ItemUse::NONE
        };
        assert_eq!(icon(&armour, "gui", &quartz, &world), "item/x_quartz_trim");
        assert_eq!(icon(&armour, "gui", &ItemUse::NONE, &world), "item/x");
    }

    #[test]
    fn a_dye_picks_the_model_and_its_colour() {
        let world = ItemWorld::default();
        let dyed = |rgb| ItemUse {
            dye: Some(rgb),
            ..ItemUse::NONE
        };
        let horse = tree(
            r#"{"type":"minecraft:model","model":"minecraft:item/x",
            "tints":[{"type":"minecraft:dye","default":-6265536}]}"#,
        );
        assert_eq!(horse.pick("gui", &ItemUse::NONE, &world), (0, 0));
        assert!(horse.leaf(0).icon.is_some());
        assert_ne!(horse.pick("gui", &dyed(0), &world), (0, 0));
        assert_ne!(
            horse.pick("gui", &dyed(0xFF), &world),
            horse.pick("gui", &dyed(0xFF00), &world)
        );
        let wolf = r#"{"type":"minecraft:condition","property":"minecraft:has_component",
            "component":"minecraft:dyed_color","on_false":{"type":"minecraft:model","model":"item/a"},
            "on_true":{"type":"minecraft:model","model":"item/b"}}"#;
        assert_eq!(icon(&tree(wolf), "gui", &ItemUse::NONE, &world), "item/a");
        assert_eq!(icon(&tree(wolf), "gui", &dyed(0xFF), &world), "item/b");
        assert_eq!(
            tree(wolf).pick("gui", &dyed(0xFF), &world),
            tree(wolf).pick("gui", &dyed(0xFF00), &world)
        );
        let other = Json::parse(&wolf.replace("dyed_color", "rarity")).unwrap();
        assert!(ModelTree::compile(&other).is_none());
    }

    #[test]
    fn a_block_state_select_matches_its_property() {
        let light = tree(
            r#"{"type":"minecraft:select","property":"minecraft:block_state","block_state_property":"level",
            "cases":[{"when":"7","model":{"type":"minecraft:model","model":"minecraft:item/light_07"}}],
            "fallback":{"type":"minecraft:model","model":"minecraft:item/light"}}"#,
        );
        let world = ItemWorld::default();
        let at = |p, v| ItemUse {
            block_state: block_state_index(p, v),
            ..ItemUse::NONE
        };
        assert_eq!(
            icon(&light, "gui", &at("level", "7"), &world),
            "item/light_07"
        );
        assert_eq!(icon(&light, "gui", &ItemUse::NONE, &world), "item/light");
        assert_eq!(
            icon(&light, "gui", &at("mode", "log"), &world),
            "item/light"
        );
    }

    fn custom(floats: &[f32], flags: &[bool], strings: &[&str], colors: &[i32]) -> Arc<CustomData> {
        CustomData::new(CustomModelData {
            floats: floats.to_vec(),
            flags: flags.to_vec(),
            strings: strings.iter().map(|s| s.to_string()).collect(),
            colors: colors.to_vec(),
        })
    }

    #[test]
    fn custom_model_data_picks_by_flag_string_and_float() {
        let item = tree(
            r#"{"type":"minecraft:condition","property":"minecraft:custom_model_data","index":1,
            "on_true":{"type":"minecraft:select","property":"minecraft:custom_model_data",
              "cases":[{"when":["a:b","c"],"model":{"type":"minecraft:model","model":"x:item/named"}}],
              "fallback":{"type":"minecraft:model","model":"x:item/unnamed"}},
            "on_false":{"type":"minecraft:range_dispatch","property":"minecraft:custom_model_data",
              "fallback":{"type":"minecraft:model","model":"x:item/rest"},
              "entries":[{"threshold":2,"model":{"type":"minecraft:model","model":"x:item/two"}},
                         {"threshold":1,"model":{"type":"minecraft:model","model":"x:item/one"}}]}}"#,
        );
        let world = ItemWorld::default();
        let with = |c: Arc<CustomData>| {
            icon(
                &item,
                "gui",
                &ItemUse {
                    custom: Some(&c),
                    ..ItemUse::NONE
                },
                &world,
            )
        };
        assert_eq!(icon(&item, "gui", &ItemUse::NONE, &world), "x:item/rest");
        assert_eq!(with(custom(&[1.0], &[], &[], &[])), "x:item/one");
        assert_eq!(with(custom(&[2.5], &[true], &[], &[])), "x:item/two");
        assert_eq!(
            with(custom(&[], &[false, true], &["a:b"], &[])),
            "x:item/named"
        );
        assert_eq!(
            with(custom(&[], &[false, true], &["b"], &[])),
            "x:item/unnamed"
        );
        assert!(item.leaves().iter().all(|leaf| leaf.runtime));
    }

    #[test]
    fn a_painting_variant_picks_by_its_whole_id() {
        let item = tree(
            r#"{"type":"minecraft:select","property":"minecraft:component","component":"minecraft:painting/variant",
            "cases":[{"when":"x:kebab","model":{"type":"minecraft:model","model":"x:item/own"}},
                     {"when":["minecraft:kebab","aztec"],"model":{"type":"minecraft:model","model":"x:item/vanilla"}}],
            "fallback":{"type":"minecraft:model","model":"item/painting"}}"#,
        );
        let world = ItemWorld::default();
        let with = |id| {
            let use_ = ItemUse {
                painting: Some(painting_name(id)),
                ..ItemUse::NONE
            };
            let kept = ItemState::of(&use_, &world);
            assert_eq!(
                item.pick("gui", &use_, &world),
                item.pick("gui", &kept.use_(), &kept.world)
            );
            icon(&item, "gui", &use_, &world)
        };
        assert_eq!(icon(&item, "gui", &ItemUse::NONE, &world), "item/painting");
        assert_eq!(with("x:kebab"), "x:item/own");
        assert_eq!(with("minecraft:kebab"), "x:item/vanilla");
        assert_eq!(with("kebab"), "x:item/vanilla");
        assert_eq!(with("minecraft:aztec"), "x:item/vanilla");
        assert_eq!(with("y:kebab"), "item/painting");
        assert!(item.leaves().iter().all(|leaf| leaf.runtime));
        let other = r#"{"type":"minecraft:select","property":"minecraft:component","component":"minecraft:rarity",
            "cases":[{"when":"epic","model":{"type":"minecraft:model","model":"x:item/own"}}]}"#;
        assert!(ModelTree::compile(&Json::parse(other).unwrap()).is_none());
    }

    #[test]
    fn a_tint_and_a_composite_layer_tell_states_of_one_leaf_apart() {
        let tinted = tree(
            r#"{"type":"minecraft:model","model":"x:item/a",
            "tints":[{"type":"minecraft:custom_model_data","default":-1}]}"#,
        );
        let layered = tree(
            r#"{"type":"minecraft:composite","models":[
              {"type":"minecraft:model","model":"x:item/a"},
              {"type":"minecraft:condition","property":"minecraft:custom_model_data",
               "on_true":{"type":"minecraft:model","model":"x:item/b"},
               "on_false":{"type":"minecraft:model","model":"x:item/c"}}]}"#,
        );
        let world = ItemWorld::default();
        let pick = |tree: &ModelTree, c: &Arc<CustomData>| {
            tree.pick(
                "gui",
                &ItemUse {
                    custom: Some(c),
                    ..ItemUse::NONE
                },
                &world,
            )
        };
        let (red, blue) = (
            custom(&[], &[], &[], &[0xFF0000]),
            custom(&[], &[], &[], &[0xFF]),
        );
        assert_eq!(tinted.pick("gui", &ItemUse::NONE, &world), (0, 0));
        assert_eq!(pick(&tinted, &red), pick(&tinted, &red.clone()));
        assert_ne!(pick(&tinted, &red), pick(&tinted, &blue));
        let shot = custom(&[7.0], &[true], &["x"], &[0xFF0000]);
        assert_eq!(pick(&tinted, &red), pick(&tinted, &shot));
        assert!(red != shot);
        assert_eq!(pick(&tinted, &custom(&[7.0], &[], &[], &[])), (0, 0));
        assert_eq!(pick(&layered, &red), pick(&layered, &blue));
        assert_ne!(
            pick(&layered, &red),
            pick(&layered, &custom(&[], &[true], &[], &[]))
        );
        assert_eq!(
            parse_leaf_key(&leaf_key("x:item/y", 7, 0x1F)),
            ("x:item/y", Some(7))
        );
        assert_eq!(parse_leaf_key("x:item/y@"), ("x:item/y", None));
    }

    #[test]
    fn leaves_that_tint_one_model_differently_have_keys_of_their_own() {
        let leaf = |tints: &str| {
            format!(r#"{{"type":"minecraft:model","model":"minecraft:item/a"{tints}}}"#)
        };
        let two = |a: &str, b: &str| {
            tree(&format!(
                r#"{{"type":"minecraft:condition","property":"minecraft:using_item","on_false":{},"on_true":{}}}"#,
                leaf(a),
                leaf(b)
            ))
        };
        let red = r#","tints":[{"type":"minecraft:constant","value":16711680}]"#;
        let dye = r#","tints":[{"type":"minecraft:dye","default":-6265536}]"#;
        let keys = |tree: &ModelTree| {
            assert!(
                tree.leaves()
                    .iter()
                    .all(|leaf| leaf.model.as_deref() == Some("item/a"))
            );
            (tree.leaf(0).icon.clone(), tree.leaf(1).icon.clone())
        };
        let (a, b) = keys(&two(red, dye));
        assert_ne!(a, b);
        assert!(a.is_some_and(|key| key.starts_with("item/a#")));
        let (a, b) = keys(&two(dye, dye));
        assert_eq!(a, b);
        assert_eq!(
            keys(&two("", r#","tints":[]"#)),
            (Some("item/a".into()), Some("item/a".into()))
        );
    }

    #[test]
    fn a_branch_left_out_is_a_leaf_of_its_own() {
        let world = ItemWorld::default();
        let select = tree(
            r#"{"type":"minecraft:select","property":"minecraft:display_context",
            "cases":[{"when":"gui","model":{"type":"minecraft:model","model":"minecraft:item/a"}}]}"#,
        );
        assert_eq!(icon(&select, "gui", &ItemUse::NONE, &world), "item/a");
        assert_eq!(icon(&select, "ground", &ItemUse::NONE, &world), "");
        let empty = tree(
            r#"{"type":"minecraft:select","property":"minecraft:display_context","cases":[]}"#,
        );
        assert_eq!(icon(&empty, "gui", &ItemUse::NONE, &world), "");
    }

    #[test]
    fn a_definition_past_the_node_limit_is_refused() {
        let ranges = |entries: usize| {
            let entry =
                r#"{"threshold":1,"model":{"type":"minecraft:model","model":"minecraft:item/a"}}"#;
            Json::parse(&format!(
                r#"{{"type":"minecraft:range_dispatch","property":"minecraft:custom_model_data","entries":[{}]}}"#,
                vec![entry; entries].join(",")
            ))
            .unwrap()
        };
        let full = ModelTree::compile(&ranges(MAX_NODES - 2)).expect("fits");
        assert_eq!(full.nodes.len(), MAX_NODES);
        assert!(ModelTree::compile(&ranges(MAX_NODES - 1)).is_none());
    }

    #[test]
    fn a_compass_points_at_spawn() {
        let use_ = ItemUse {
            owner: Some(Owner {
                pos: [0.5, 0.5, 0.5],
                yaw: 0.0,
                local: false,
                seed: 0,
            }),
            ..ItemUse::NONE
        };
        let world = ItemWorld {
            spawn: Some([10, 0, 0]),
            ..ItemWorld::default()
        };
        let value = compass(Target::Spawn, true, &use_, &world);
        assert!((value - 0.75).abs() < 1e-6, "{value}");
        assert_eq!(compass(Target::Spawn, true, &ItemUse::NONE, &world), 0.0);
    }

    #[test]
    fn the_wobbler_settles_on_its_target() {
        let mut w = Wobbler::default();
        for _ in 0..400 {
            w.update(0.3, 0.8);
        }
        assert!((w.rotation - 0.3).abs() < 1e-3, "{}", w.rotation);
    }
}
