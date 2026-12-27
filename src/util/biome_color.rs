use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};

use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum GrassModifier {
    None,
    DarkForest,
    Swamp,
}

impl GrassModifier {
    fn parse(name: &str) -> GrassModifier {
        match name {
            "dark_forest" => GrassModifier::DarkForest,
            "swamp" => GrassModifier::Swamp,
            _ => GrassModifier::None,
        }
    }
}

struct FallbackRow {
    name: &'static str,
    temperature: f64,
    downfall: f64,
    water: u32,
    grass_override: Option<u32>,
    foliage_override: Option<u32>,
    modifier: GrassModifier,
    dry_foliage_override: Option<u32>,
}

const fn row(name: &'static str, temperature: f64, downfall: f64, water: u32) -> FallbackRow {
    FallbackRow {
        name,
        temperature,
        downfall,
        water,
        grass_override: None,
        foliage_override: None,
        modifier: GrassModifier::None,
        dry_foliage_override: None,
    }
}

struct BiomeRow {
    name: String,
    temperature: f64,
    downfall: f64,
    water: u32,
    grass_override: Option<u32>,
    foliage_override: Option<u32>,
    modifier: GrassModifier,
    dry_foliage_override: Option<u32>,
    env: BiomeEnv,
    ambient_particles: Vec<(azalea::entity::particle::Particle, f32)>,
}

impl From<&FallbackRow> for BiomeRow {
    fn from(row: &FallbackRow) -> Self {
        BiomeRow {
            name: row.name.to_owned(),
            temperature: row.temperature,
            downfall: row.downfall,
            water: row.water,
            grass_override: row.grass_override,
            foliage_override: row.foliage_override,
            modifier: row.modifier,
            dry_foliage_override: row.dry_foliage_override,
            ambient_particles: Vec::new(),
            env: BiomeEnv {
                temperature: row.temperature as f32,
                ..BiomeEnv::NONE
            },
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ColorAttr {
    Set(u32),
    Multiply(u32),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FloatAttr {
    Set(f32),
    Multiply(f32),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct BiomeEnv {
    pub sky_color: Option<ColorAttr>,
    pub fog_color: Option<ColorAttr>,
    pub water_fog_color: Option<ColorAttr>,
    pub fog_start_distance: Option<FloatAttr>,
    pub fog_end_distance: Option<FloatAttr>,
    pub sky_fog_end_distance: Option<FloatAttr>,
    pub water_fog_start_distance: Option<FloatAttr>,
    pub water_fog_end_distance: Option<FloatAttr>,
    pub has_precipitation: bool,
    pub frozen: bool,
    pub temperature: f32,
}

impl BiomeEnv {
    pub const NONE: BiomeEnv = BiomeEnv {
        sky_color: None,
        fog_color: None,
        water_fog_color: None,
        fog_start_distance: None,
        fog_end_distance: None,
        sky_fog_end_distance: None,
        water_fog_start_distance: None,
        water_fog_end_distance: None,
        has_precipitation: false,
        frozen: false,
        temperature: 0.0,
    };

    pub fn is_identity(&self) -> bool {
        self.sky_color.is_none()
            && self.fog_color.is_none()
            && self.water_fog_color.is_none()
            && self.fog_start_distance.is_none()
            && self.fog_end_distance.is_none()
            && self.sky_fog_end_distance.is_none()
            && self.water_fog_start_distance.is_none()
            && self.water_fog_end_distance.is_none()
    }
}

fn color_attr(attributes: Option<&Value>, key: &str) -> Option<ColorAttr> {
    let entry = attributes?.get(key)?;
    if let Some(argument) = entry.get("argument") {
        let value = crate::util::datapack::hex_rgb(argument)?;
        return match entry.get("modifier").and_then(Value::as_str) {
            Some("multiply_rgb" | "multiply_argb") => Some(ColorAttr::Multiply(value)),
            _ => None,
        };
    }
    crate::util::datapack::hex_rgb(entry).map(ColorAttr::Set)
}

fn float_attr(attributes: Option<&Value>, key: &str) -> Option<FloatAttr> {
    let entry = attributes?.get(key)?;
    if let Some(argument) = entry.get("argument") {
        let value = argument.as_f64()? as f32;
        return match entry.get("modifier").and_then(Value::as_str) {
            Some("multiply") => Some(FloatAttr::Multiply(value)),
            _ => None,
        };
    }
    entry.as_f64().map(|v| FloatAttr::Set(v as f32))
}

fn env_from_json(json: &Value, temperature: f64) -> BiomeEnv {
    let attributes = json.get("attributes");
    BiomeEnv {
        sky_color: color_attr(attributes, "minecraft:visual/sky_color"),
        fog_color: color_attr(attributes, "minecraft:visual/fog_color"),
        water_fog_color: color_attr(attributes, "minecraft:visual/water_fog_color"),
        fog_start_distance: float_attr(attributes, "minecraft:visual/fog_start_distance"),
        fog_end_distance: float_attr(attributes, "minecraft:visual/fog_end_distance"),
        sky_fog_end_distance: float_attr(attributes, "minecraft:visual/sky_fog_end_distance"),
        water_fog_start_distance: float_attr(
            attributes,
            "minecraft:visual/water_fog_start_distance",
        ),
        water_fog_end_distance: float_attr(attributes, "minecraft:visual/water_fog_end_distance"),
        has_precipitation: json
            .get("has_precipitation")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        frozen: json
            .get("temperature_modifier")
            .and_then(Value::as_str)
            .is_some_and(|m| m == "frozen"),
        temperature: temperature as f32,
    }
}

fn parse_ambient_particles(json: &Value) -> Vec<(azalea::entity::particle::Particle, f32)> {
    let Some(list) = json
        .get("attributes")
        .and_then(|a| a.get("minecraft:visual/ambient_particles"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|entry| {
            let kind = entry
                .get("particle")?
                .get("type")?
                .as_str()?
                .parse::<azalea_registry::builtin::ParticleKind>()
                .ok()?;
            let probability = entry.get("probability")?.as_f64()? as f32;
            Some((azalea::entity::particle::Particle::from(kind), probability))
        })
        .collect()
}

const DEFAULT_WATER_COLOR: u32 = 0x3f76e4;

fn rows_from_datapack() -> Vec<BiomeRow> {
    crate::util::datapack::entries("worldgen/biome")
        .into_iter()
        .filter_map(|(name, json)| {
            let temperature = json.get("temperature")?.as_f64()?;
            let downfall = json.get("downfall")?.as_f64()?;
            let effects = json.get("effects");
            let color = |key: &str| {
                effects
                    .and_then(|e| e.get(key))
                    .and_then(crate::util::datapack::hex_rgb)
            };
            let modifier = GrassModifier::parse(
                effects
                    .and_then(|e| e.get("grass_color_modifier"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("none"),
            );
            Some(BiomeRow {
                name,
                temperature,
                downfall,
                water: color("water_color").unwrap_or(DEFAULT_WATER_COLOR),
                grass_override: color("grass_color"),
                foliage_override: color("foliage_color"),
                modifier,
                dry_foliage_override: color("dry_foliage_color"),
                env: env_from_json(&json, temperature),
                ambient_particles: parse_ambient_particles(&json),
            })
        })
        .collect()
}

pub const GRASS_TINTED_BLOCKS: &[&str] = &[
    "grass_block",
    "short_grass",
    "fern",
    "tall_grass",
    "large_fern",
    "sugar_cane",
    "bush",
    "pink_petals",
    "wildflowers",
    "potted_fern",
];

#[derive(Clone, Copy, Default)]
pub(crate) struct BiomeTint {
    pub(crate) grass: [u8; 3],
    pub(crate) foliage: [u8; 3],
    pub(crate) water: [u8; 3],
    dry_foliage: [u8; 3],
}

#[derive(Clone, Copy)]
struct BiomeRatio {
    grass: [f32; 3],
    foliage: [f32; 3],
    water: [f32; 3],
    dry_foliage: [f32; 3],
}

const BIOME_DATA: &[FallbackRow] = &[
    FallbackRow {
        grass_override: Some(0x90814d),
        foliage_override: Some(0x9e814d),
        ..row("badlands", 2.0, 0.0, 0x3f76e4)
    },
    row("bamboo_jungle", 0.95, 0.9, 0x3f76e4),
    row("basalt_deltas", 2.0, 0.0, 0x3f76e4),
    row("beach", 0.8, 0.4, 0x3f76e4),
    row("birch_forest", 0.6, 0.6, 0x3f76e4),
    FallbackRow {
        grass_override: Some(0xb6db61),
        foliage_override: Some(0xb6db61),
        ..row("cherry_grove", 0.5, 0.8, 0x5db7ef)
    },
    row("cold_ocean", 0.5, 0.5, 0x3d57d6),
    row("crimson_forest", 2.0, 0.0, 0x3f76e4),
    FallbackRow {
        modifier: GrassModifier::DarkForest,
        dry_foliage_override: Some(0x7b5334),
        ..row("dark_forest", 0.7, 0.8, 0x3f76e4)
    },
    row("deep_cold_ocean", 0.5, 0.5, 0x3d57d6),
    row("deep_dark", 0.8, 0.4, 0x3f76e4),
    row("deep_frozen_ocean", 0.5, 0.5, 0x3938c9),
    row("deep_lukewarm_ocean", 0.5, 0.5, 0x45adf2),
    row("deep_ocean", 0.5, 0.5, 0x3f76e4),
    row("desert", 2.0, 0.0, 0x3f76e4),
    row("dripstone_caves", 0.8, 0.4, 0x3f76e4),
    row("end_barrens", 0.5, 0.5, 0x3f76e4),
    row("end_highlands", 0.5, 0.5, 0x3f76e4),
    row("end_midlands", 0.5, 0.5, 0x3f76e4),
    FallbackRow {
        grass_override: Some(0x90814d),
        foliage_override: Some(0x9e814d),
        ..row("eroded_badlands", 2.0, 0.0, 0x3f76e4)
    },
    row("flower_forest", 0.7, 0.8, 0x3f76e4),
    row("forest", 0.7, 0.8, 0x3f76e4),
    row("frozen_ocean", 0.0, 0.5, 0x3938c9),
    row("frozen_peaks", -0.7, 0.9, 0x3f76e4),
    row("frozen_river", 0.0, 0.5, 0x3938c9),
    row("grove", -0.2, 0.8, 0x3f76e4),
    row("ice_spikes", 0.0, 0.5, 0x3f76e4),
    row("jagged_peaks", -0.7, 0.9, 0x3f76e4),
    row("jungle", 0.95, 0.9, 0x3f76e4),
    row("lukewarm_ocean", 0.5, 0.5, 0x45adf2),
    row("lush_caves", 0.5, 0.5, 0x3f76e4),
    FallbackRow {
        foliage_override: Some(0x8db127),
        modifier: GrassModifier::Swamp,
        dry_foliage_override: Some(0x7b5334),
        ..row("mangrove_swamp", 0.8, 0.9, 0x3a7a6a)
    },
    row("meadow", 0.5, 0.8, 0x0e4ecf),
    row("mushroom_fields", 0.9, 1.0, 0x3f76e4),
    row("nether_wastes", 2.0, 0.0, 0x3f76e4),
    row("ocean", 0.5, 0.5, 0x3f76e4),
    row("old_growth_birch_forest", 0.6, 0.6, 0x3f76e4),
    row("old_growth_pine_taiga", 0.3, 0.8, 0x3f76e4),
    row("old_growth_spruce_taiga", 0.25, 0.8, 0x3f76e4),
    FallbackRow {
        grass_override: Some(0x778272),
        foliage_override: Some(0x878d76),
        dry_foliage_override: Some(0xa0a69c),
        ..row("pale_garden", 0.7, 0.8, 0x76889d)
    },
    row("plains", 0.8, 0.4, 0x3f76e4),
    row("river", 0.5, 0.5, 0x3f76e4),
    row("savanna", 2.0, 0.0, 0x3f76e4),
    row("savanna_plateau", 2.0, 0.0, 0x3f76e4),
    row("small_end_islands", 0.5, 0.5, 0x3f76e4),
    row("snowy_beach", 0.05, 0.3, 0x3d57d6),
    row("snowy_plains", 0.0, 0.5, 0x3f76e4),
    row("snowy_slopes", -0.3, 0.9, 0x3f76e4),
    row("snowy_taiga", -0.5, 0.4, 0x3d57d6),
    row("soul_sand_valley", 2.0, 0.0, 0x3f76e4),
    row("sparse_jungle", 0.95, 0.8, 0x3f76e4),
    row("stony_peaks", 1.0, 0.3, 0x3f76e4),
    row("stony_shore", 0.2, 0.3, 0x3f76e4),
    row("sunflower_plains", 0.8, 0.4, 0x3f76e4),
    FallbackRow {
        foliage_override: Some(0x6a7039),
        modifier: GrassModifier::Swamp,
        dry_foliage_override: Some(0x7b5334),
        ..row("swamp", 0.8, 0.9, 0x617b64)
    },
    row("taiga", 0.25, 0.8, 0x3f76e4),
    row("the_end", 0.5, 0.5, 0x3f76e4),
    row("the_void", 0.5, 0.5, 0x3f76e4),
    row("warm_ocean", 0.5, 0.5, 0x43d5ee),
    row("warped_forest", 2.0, 0.0, 0x3f76e4),
    row("windswept_forest", 0.2, 0.3, 0x3f76e4),
    row("windswept_gravelly_hills", 0.2, 0.3, 0x3f76e4),
    row("windswept_hills", 0.2, 0.3, 0x3f76e4),
    row("windswept_savanna", 2.0, 0.0, 0x3f76e4),
    FallbackRow {
        grass_override: Some(0x90814d),
        foliage_override: Some(0x9e814d),
        ..row("wooded_badlands", 2.0, 0.0, 0x3f76e4)
    },
];

fn hex_to_rgb(v: u32) -> [u8; 3] {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

fn colormap_sample(map: &image::RgbaImage, temp: f64, downfall: f64) -> [u8; 3] {
    let temp = temp.clamp(0.0, 1.0);
    let rain = downfall.clamp(0.0, 1.0) * temp;
    let x = ((1.0 - temp) * 255.0) as u32;
    let y = ((1.0 - rain) * 255.0) as u32;
    let px = map.get_pixel(x.min(map.width() - 1), y.min(map.height() - 1));
    [px[0], px[1], px[2]]
}

fn dark_forest_modifier(base: [u8; 3]) -> [u8; 3] {
    let base = u32::from_be_bytes([0, base[0], base[1], base[2]]);
    let mixed = ((base & 0x00FE_FEFE) + 0x0028_340a) >> 1;
    hex_to_rgb(mixed)
}

fn load_colormap(colormap_dir: &str, name: &str) -> Option<image::RgbaImage> {
    let path = format!("{}/{}.png", colormap_dir, name);
    let bytes = crate::platform::assets::read(&path)?;
    image::load_from_memory(&bytes)
        .ok()
        .map(|img| img.to_rgba8())
}

fn tint_for(
    row: &BiomeRow,
    grass_map: &image::RgbaImage,
    foliage_map: &image::RgbaImage,
    dry_foliage_map: &image::RgbaImage,
) -> BiomeTint {
    let base_grass = row
        .grass_override
        .map(hex_to_rgb)
        .unwrap_or_else(|| colormap_sample(grass_map, row.temperature, row.downfall));
    let grass = match row.modifier {
        GrassModifier::DarkForest => dark_forest_modifier(base_grass),
        GrassModifier::Swamp => hex_to_rgb(0x6a7039),
        GrassModifier::None => base_grass,
    };

    let foliage = row
        .foliage_override
        .map(hex_to_rgb)
        .unwrap_or_else(|| colormap_sample(foliage_map, row.temperature, row.downfall));

    let dry_foliage = row
        .dry_foliage_override
        .map(hex_to_rgb)
        .unwrap_or_else(|| colormap_sample(dry_foliage_map, row.temperature, row.downfall));

    BiomeTint {
        grass,
        foliage,
        water: hex_to_rgb(row.water),
        dry_foliage,
    }
}

fn ratio(color: [u8; 3], base: [u8; 3]) -> [f32; 3] {
    std::array::from_fn(|i| {
        let base = crate::util::mth::srgb_byte_to_linear(base[i]).max(1e-4);
        crate::util::mth::srgb_byte_to_linear(color[i]) / base
    })
}

struct Table {
    rows: Vec<BiomeRow>,
    index_by_name: HashMap<String, u8>,
    envs: Vec<BiomeEnv>,
    downfalls: Vec<f32>,
    any_env: bool,
    any_ambient_particles: bool,
}

static TABLE: OnceLock<Table> = OnceLock::new();

static PRE_DOWNLOAD: OnceLock<Table> = OnceLock::new();

fn table() -> &'static Table {
    if let Some(table) = TABLE.get() {
        return table;
    }
    let datapack_rows = rows_from_datapack();
    if datapack_rows.is_empty() && !crate::assets_present() {
        return PRE_DOWNLOAD
            .get_or_init(|| Table::from_rows(BIOME_DATA.iter().map(BiomeRow::from).collect()));
    }
    TABLE.get_or_init(|| {
        let rows: Vec<BiomeRow> = if datapack_rows.is_empty() {
            crate::log_warn!(
                "biome",
                "no worldgen/biome entries on disk; using the built-in fallback table"
            );
            BIOME_DATA.iter().map(BiomeRow::from).collect()
        } else {
            datapack_rows
        };
        crate::log_info!("biome", "{} biomes loaded", rows.len());
        Table::from_rows(rows)
    })
}

impl Table {
    fn from_rows(rows: Vec<BiomeRow>) -> Table {
        let index_by_name = rows
            .iter()
            .enumerate()
            .map(|(i, row)| (row.name.clone(), i as u8))
            .collect();
        let envs: Vec<BiomeEnv> = rows.iter().map(|row| row.env).collect();
        let downfalls = rows.iter().map(|row| row.downfall as f32).collect();
        let any_env = envs.iter().any(|env| !env.is_identity());
        let any_ambient_particles = rows.iter().any(|row| !row.ambient_particles.is_empty());
        Table {
            rows,
            index_by_name,
            envs,
            downfalls,
            any_env,
            any_ambient_particles,
        }
    }
}

pub struct Tints {
    ratios: Vec<BiomeRatio>,
    absolute: Vec<BiomeTint>,
    plains: BiomeTint,
}

pub struct Plains {
    pub grass: [u8; 4],
    pub foliage: [u8; 4],
    pub dry_foliage: [u8; 4],
}

const UNTINTED: [u8; 4] = [255, 255, 255, 255];

impl Tints {
    pub fn load(colormap_dir: &str) -> Option<Tints> {
        let grass_map = load_colormap(colormap_dir, "grass");
        let foliage_map = load_colormap(colormap_dir, "foliage");
        let dry_foliage_map = load_colormap(colormap_dir, "dry_foliage").unwrap_or_else(|| {
            image::RgbaImage::from_pixel(1, 1, image::Rgba([0x5c, 0x3c, 0x32, 255]))
        });
        let (Some(grass_map), Some(foliage_map)) = (grass_map, foliage_map) else {
            crate::log_warn!(
                "biome",
                "could not load colormap(s) in {colormap_dir}; biome tint disabled"
            );
            return None;
        };
        let rows = &table().rows;
        let absolute: Vec<BiomeTint> = rows
            .iter()
            .map(|row| tint_for(row, &grass_map, &foliage_map, &dry_foliage_map))
            .collect();
        let plains = absolute
            .iter()
            .zip(rows)
            .find(|(_, row)| row.name == "plains")
            .map(|(t, _)| *t)
            .unwrap_or_default();
        let ratios = absolute
            .iter()
            .map(|t| BiomeRatio {
                grass: ratio(t.grass, plains.grass),
                foliage: ratio(t.foliage, plains.foliage),
                water: ratio(t.water, plains.water),
                dry_foliage: ratio(t.dry_foliage, plains.dry_foliage),
            })
            .collect();
        Some(Tints {
            ratios,
            absolute,
            plains,
        })
    }

    pub fn plains(tints: Option<&Tints>) -> Plains {
        let rgba = |c: [u8; 3]| [c[0], c[1], c[2], 255];
        match tints {
            Some(t) => Plains {
                grass: rgba(t.plains.grass),
                foliage: rgba(t.plains.foliage),
                dry_foliage: rgba(t.plains.dry_foliage),
            },
            None => Plains {
                grass: UNTINTED,
                foliage: UNTINTED,
                dry_foliage: UNTINTED,
            },
        }
    }
}

static TINTS: parking_lot::RwLock<Option<Arc<Tints>>> = parking_lot::RwLock::new(None);
static TINTS_VERSION: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static LOCAL_TINTS: RefCell<(u32, Option<Arc<Tints>>)> = const { RefCell::new((0, None)) };
}

pub fn publish(tints: Option<Tints>) {
    *TINTS.write() = tints.map(Arc::new);
    TINTS_VERSION.fetch_add(1, Ordering::Release);
}

pub(crate) fn with_tints<R>(f: impl FnOnce(Option<&Tints>) -> R) -> R {
    let version = TINTS_VERSION.load(Ordering::Acquire);
    LOCAL_TINTS.with_borrow_mut(|(seen, local)| {
        if *seen != version {
            *local = TINTS.read().clone();
            *seen = version;
        }
        f(local.as_deref())
    })
}

pub fn map_biomes<T>(
    registries: &azalea_core::registry_holder::RegistryHolder,
    mut f: impl FnMut(&str) -> T,
) -> Vec<T> {
    let registry = azalea::Identifier::from("worldgen/biome");
    let mut out = Vec::new();
    while let Some(ident) = registries.protocol_id_to_identifier(registry.clone(), out.len() as u32)
    {
        out.push(f(ident.path()));
    }
    out
}

pub fn biome_index(name: &str) -> Option<u8> {
    table().index_by_name.get(name).copied()
}

pub fn env(idx: u8) -> &'static BiomeEnv {
    static NONE: BiomeEnv = BiomeEnv::NONE;
    table().envs.get(idx as usize).unwrap_or(&NONE)
}

pub fn downfall(idx: u8) -> f32 {
    table().downfalls.get(idx as usize).copied().unwrap_or(0.0)
}

pub fn any_biome_env() -> bool {
    table().any_env
}

pub fn ambient_particles(idx: u8) -> &'static [(azalea::entity::particle::Particle, f32)] {
    table()
        .rows
        .get(idx as usize)
        .map_or(&[][..], |row| row.ambient_particles.as_slice())
}

pub fn any_ambient_particles() -> bool {
    table().any_ambient_particles
}

pub const NEUTRAL: [f32; 3] = [1.0, 1.0, 1.0];

fn lookup(idx: u8, pick: fn(&BiomeRatio) -> [f32; 3]) -> [f32; 3] {
    with_tints(|t| {
        t.and_then(|t| t.ratios.get(idx as usize))
            .map_or(NEUTRAL, pick)
    })
}

#[cfg(seed_lod)]
pub(crate) fn absolute(idx: u8) -> BiomeTint {
    with_tints(|t| {
        t.map_or(BiomeTint::default(), |t| {
            *t.absolute.get(idx as usize).unwrap_or(&t.plains)
        })
    })
}

#[cfg(feature = "shader_support")]
fn pack_colour(idx: u8, pick: fn(&BiomeTint) -> [u8; 3]) -> [f32; 3] {
    let tint = with_tints(|t| {
        t.map_or([255; 3], |t| {
            pick(t.absolute.get(idx as usize).unwrap_or(&t.plains))
        })
    });
    tint.map(|c| f32::from(c) / 255.0)
}

#[cfg(feature = "shader_support")]
pub fn pack_grass(idx: u8) -> [f32; 3] {
    pack_colour(idx, |t| t.grass)
}
#[cfg(feature = "shader_support")]
pub fn pack_foliage(idx: u8) -> [f32; 3] {
    pack_colour(idx, |t| t.foliage)
}
#[cfg(feature = "shader_support")]
pub fn pack_water(idx: u8) -> [f32; 3] {
    pack_colour(idx, |t| t.water)
}
#[cfg(feature = "shader_support")]
pub fn pack_dry_foliage(idx: u8) -> [f32; 3] {
    pack_colour(idx, |t| t.dry_foliage)
}

pub fn grass_ratio(idx: u8) -> [f32; 3] {
    lookup(idx, |r| r.grass)
}
pub fn foliage_ratio(idx: u8) -> [f32; 3] {
    lookup(idx, |r| r.foliage)
}
pub fn water_ratio(idx: u8) -> [f32; 3] {
    lookup(idx, |r| r.water)
}
pub fn dry_foliage_ratio(idx: u8) -> [f32; 3] {
    lookup(idx, |r| r.dry_foliage)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TintMap {
    Grass,
    Foliage,
    DryFoliage,
    Water,
}

impl TintMap {
    pub const COUNT: usize = 4;

    #[inline]
    pub fn ratio(self, idx: u8) -> [f32; 3] {
        match self {
            TintMap::Grass => grass_ratio(idx),
            TintMap::Foliage => foliage_ratio(idx),
            TintMap::DryFoliage => dry_foliage_ratio(idx),
            TintMap::Water => water_ratio(idx),
        }
    }

    #[cfg(feature = "shader_support")]
    #[inline]
    pub fn pack(self, idx: u8) -> [f32; 3] {
        match self {
            TintMap::Grass => pack_grass(idx),
            TintMap::Foliage => pack_foliage(idx),
            TintMap::DryFoliage => pack_dry_foliage(idx),
            TintMap::Water => pack_water(idx),
        }
    }

    fn colour(self, tint: &BiomeTint) -> [u8; 3] {
        match self {
            TintMap::Grass => tint.grass,
            TintMap::Foliage => tint.foliage,
            TintMap::DryFoliage => tint.dry_foliage,
            TintMap::Water => tint.water,
        }
    }
}

pub(crate) fn blend_sources<const N: usize>(
    map: TintMap,
    cells: &[u8; N],
) -> Option<([[u16; 4]; N], [u8; 3])> {
    with_tints(|t| {
        let t = t?;
        let sources = cells.map(|idx| match t.absolute.get(idx as usize) {
            Some(tint) => {
                let [r, g, b] = map.colour(tint).map(u16::from);
                [r, g, b, 1]
            }
            None => [0; 4],
        });
        Some((sources, map.colour(&t.plains)))
    })
}

pub fn stem_ratio(age: u8) -> [f32; 3] {
    let age = age.min(7);
    [age * 32, 255 - age * 8, age * 4].map(|c| f32::from(c) / 255.0)
}

pub fn redstone_ratio(power: u8) -> [f32; 3] {
    let p = power as f32 / 15.0;
    let red = p * 0.6 + if power > 0 { 0.4 } else { 0.3 };
    let green = (p * p * 0.7 - 0.5).clamp(0.0, 1.0);
    let blue = (p * p * 0.6 - 0.7).clamp(0.0, 1.0);
    [red, green, blue]
}

#[cfg(test)]
mod env_tests {
    use super::*;

    #[test]
    fn a_bare_string_sets_the_attribute() {
        let json = serde_json::json!({
            "attributes": { "minecraft:visual/sky_color": "#78a7ff" },
            "has_precipitation": true,
        });
        let env = env_from_json(&json, 0.8);
        assert_eq!(env.sky_color, Some(ColorAttr::Set(0x78_A7FF)));
        assert!(env.has_precipitation);
        assert!(!env.frozen);
        assert!(!env.is_identity());
    }

    #[test]
    fn a_modifier_object_multiplies() {
        let json = serde_json::json!({
            "attributes": {
                "minecraft:visual/water_fog_end_distance": {
                    "argument": 0.85,
                    "modifier": "multiply"
                }
            }
        });
        let env = env_from_json(&json, 0.8);
        assert_eq!(env.water_fog_end_distance, Some(FloatAttr::Multiply(0.85)));
    }

    #[test]
    fn an_unknown_modifier_reads_as_absent() {
        let json = serde_json::json!({
            "attributes": {
                "minecraft:visual/fog_color": { "argument": "#112233", "modifier": "subtract" },
                "minecraft:visual/fog_end_distance": { "argument": 4.0, "modifier": "maximum" }
            }
        });
        let env = env_from_json(&json, 0.0);
        assert_eq!(env.fog_color, None);
        assert_eq!(env.fog_end_distance, None);
        assert!(env.is_identity());
    }

    #[test]
    fn a_biome_with_no_attributes_is_the_identity() {
        let end = env_from_json(&serde_json::json!({ "temperature": 0.5 }), 0.5);
        assert!(end.is_identity());
        assert!(!end.has_precipitation);
        assert_eq!(end.temperature, 0.5);

        let frozen = env_from_json(
            &serde_json::json!({ "temperature_modifier": "frozen", "has_precipitation": true }),
            0.0,
        );
        assert!(frozen.frozen);
    }
}
