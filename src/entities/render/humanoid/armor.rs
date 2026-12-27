use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use azalea_inventory::ItemStack;
use azalea_inventory::components::{DyedColor, EquipmentSlot, Equippable};
use azalea_inventory::default_components::get_default_component;
use azalea_registry::builtin::{EntityKind, ItemKind};
use parking_lot::Mutex;
use serde_json::Value;

use crate::entities::geom::{BakedModel, LayerDef, PartState};
use crate::entities::models::humanoid::armor;
use crate::entities::registry::Registry;
use crate::entities::state::EntityState;
use crate::entities::{RenderSpec, TexturePath};
use crate::items::model::asset_id;
use crate::util::dye::DYES;
use crate::util::identifier;
use crate::util::reload::Reloadable;

pub type ArmorLayers = [fn() -> LayerDef; 4];

pub const HUMANOID: ArmorLayers = [
    armor::humanoid_helmet,
    armor::humanoid_chestplate,
    armor::humanoid_leggings,
    armor::humanoid_boots,
];

pub const HUSK: ArmorLayers = [
    armor::husk::<0>,
    armor::husk::<1>,
    armor::husk::<2>,
    armor::husk::<3>,
];

pub const WITHER_SKELETON: ArmorLayers = [
    armor::wither_skeleton::<0>,
    armor::wither_skeleton::<1>,
    armor::wither_skeleton::<2>,
    armor::wither_skeleton::<3>,
];

pub const GIANT: ArmorLayers = [
    armor::giant::<0>,
    armor::giant::<1>,
    armor::giant::<2>,
    armor::giant::<3>,
];

pub const PIGLIN: ArmorLayers = [
    armor::piglin::<0>,
    armor::piglin::<1>,
    armor::piglin::<2>,
    armor::piglin::<3>,
];

pub const ZOMBIE_VILLAGER: ArmorLayers = [
    armor::zombie_villager::<0>,
    armor::zombie_villager::<1>,
    armor::zombie_villager::<2>,
    armor::zombie_villager::<3>,
];

pub const ARMOR_STAND: ArmorLayers = [
    armor::armor_stand::<0>,
    armor::armor_stand::<1>,
    armor::armor_stand::<2>,
    armor::armor_stand::<3>,
];

pub const ARMOR_STAND_SMALL: ArmorLayers = [
    armor::armor_stand_small::<0>,
    armor::armor_stand_small::<1>,
    armor::armor_stand_small::<2>,
    armor::armor_stand_small::<3>,
];

#[allow(clippy::too_many_arguments)]
pub fn register_set(
    registry: &mut Registry,
    kinds: &[EntityKind],
    names: [&'static str; 4],
    layers: ArmorLayers,
    setup: fn(&BakedModel, &mut [PartState], &EntityState),
    visible: ArmorVisibility,
) {
    const TEXTURES: [fn(&EntityState) -> TexturePath; 4] = [
        piece_texture::<0>,
        piece_texture::<1>,
        piece_texture::<2>,
        piece_texture::<3>,
    ];
    const TRIM_TEXTURES: [fn(&EntityState) -> TexturePath; 4] = [
        trim_texture::<0>,
        trim_texture::<1>,
        trim_texture::<2>,
        trim_texture::<3>,
    ];
    const FOIL: [fn(&EntityState) -> bool; 4] = [foil::<0>, foil::<1>, foil::<2>, foil::<3>];
    for slot in 0..4 {
        registry.add_many(
            kinds,
            RenderSpec::new(names[slot], layers[slot], TEXTURES[slot], setup)
                .with_visible(visible.pieces[slot])
                .with_armor_glint(FOIL[slot])
                .without_hurt_overlay()
                .ignoring_invisibility(),
        );
        registry.add_many(
            kinds,
            RenderSpec::new(
                crate::util::intern(format!("{}_trim", names[slot])),
                layers[slot],
                TRIM_TEXTURES[slot],
                setup,
            )
            .with_visible(visible.trims[slot])
            .with_armor_glint(FOIL[slot])
            .with_depth_bias(1)
            .without_hurt_overlay()
            .ignoring_invisibility(),
        );
    }
    super::elytra::register(registry, kinds);
}

pub(crate) const ARMOR_SLOTS: [EquipmentSlot; 4] = [
    EquipmentSlot::Head,
    EquipmentSlot::Chest,
    EquipmentSlot::Legs,
    EquipmentSlot::Feet,
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    asset: &'static str,
    fits_slot: bool,
    dye: Option<u32>,
}

impl Look {
    pub(crate) fn of(stack: &ItemStack, slot: EquipmentSlot) -> Look {
        let Some(data) = stack.as_present() else {
            return Look::default();
        };
        let Some(equippable) = data.get_unless_removed::<Equippable>() else {
            return Look::default();
        };
        let dye = data
            .get_unless_removed::<DyedColor>()
            .map(|dyed| dyed.rgb as u32);
        Look::new(&equippable, slot, dye)
    }

    pub(crate) fn of_item(item: ItemKind, slot: EquipmentSlot) -> Look {
        get_default_component::<Equippable>(item).map_or_else(Look::default, |equippable| {
            Look::new(&equippable, slot, None)
        })
    }

    fn new(equippable: &Equippable, slot: EquipmentSlot, dye: Option<u32>) -> Look {
        match &equippable.asset_id {
            Some(id) => {
                let asset = asset_key(id);
                let dye = dye.map(|rgb| rgb & 0x00FF_FFFF);
                Look {
                    asset,
                    fits_slot: equippable.slot == slot,
                    dye: dye.map(|rgb| {
                        if takes_dye(asset) {
                            bounded_dye(rgb)
                        } else {
                            rgb
                        }
                    }),
                }
            }
            None => Look::default(),
        }
    }

    pub(crate) fn asset(self) -> Option<&'static str> {
        (!self.asset.is_empty()).then_some(self.asset)
    }

    pub(crate) fn fits(self) -> bool {
        self.fits_slot && !self.asset.is_empty()
    }
}

const MAX_ASSET_IDS: usize = 4096;

fn asset_key(id: &azalea::Identifier) -> &'static str {
    static SEEN: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    if !identifier::valid_namespace(id.namespace()) || !identifier::valid_path(id.path()) {
        return "";
    }
    let text = id.to_string();
    let key = asset_id(&text);
    let mut seen = SEEN.lock();
    if let Some(&known) = seen.get(key) {
        return known;
    }
    if seen.len() >= MAX_ASSET_IDS {
        return "";
    }
    let key: &'static str = Box::leak(key.to_owned().into_boxed_str());
    seen.insert(key);
    key
}

const EXACT_DYES: usize = 256;

fn bounded_dye(rgb: u32) -> u32 {
    if DYES.iter().any(|dye| dye.texture_diffuse == rgb) {
        return rgb;
    }
    static SEEN: Mutex<BTreeSet<u32>> = Mutex::new(BTreeSet::new());
    let mut seen = SEEN.lock();
    if seen.contains(&rgb) {
        return rgb;
    }
    if seen.len() < EXACT_DYES {
        seen.insert(rgb);
        return rgb;
    }
    coarse_dye(rgb)
}

fn coarse_dye(rgb: u32) -> u32 {
    let step = |shift: u32| (((rgb >> shift & 0xFF) * 7 + 127) / 255 * 255 / 7) << shift;
    step(16) | step(8) | step(0)
}

fn takes_dye(asset: &str) -> bool {
    equipment_assets().get(asset).is_some_and(|asset| {
        asset
            .layers
            .values()
            .flatten()
            .any(|layer| layer.dye != LayerDye::Plain)
    })
}

struct EquipmentLayer {
    texture: String,
    dye: LayerDye,
    #[cfg_attr(not(feature = "skins"), allow(dead_code))]
    player: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LayerDye {
    Plain,
    Dyeable(Option<u32>),
}

impl EquipmentLayer {
    fn color(&self, dye: Option<u32>) -> Option<u32> {
        match self.dye {
            LayerDye::Plain => Some(0x00FF_FFFF),
            LayerDye::Dyeable(undyed) => dye.or(undyed),
        }
    }
}

struct EquipmentAsset {
    layers: HashMap<String, Vec<EquipmentLayer>>,
    trim_overrides: Vec<TrimOverride>,
}

struct TrimOverride {
    material: Option<azalea::Identifier>,
    pattern: Option<azalea::Identifier>,
    texture: Option<azalea::Identifier>,
    palette: Option<azalea::Identifier>,
}

pub(crate) fn trim_override(
    asset: &str,
    material: Option<&azalea::Identifier>,
    pattern: Option<&azalea::Identifier>,
) -> Option<(Option<azalea::Identifier>, Option<azalea::Identifier>)> {
    let assets = equipment_assets();
    let found = assets.get(asset)?.trim_overrides.iter().find(|o| {
        o.material
            .as_ref()
            .is_none_or(|want| material == Some(want))
            && o.pattern.as_ref().is_none_or(|want| pattern == Some(want))
    })?;
    Some((found.texture.clone(), found.palette.clone()))
}

impl EquipmentAsset {
    fn layers(&self, layer_type: &str) -> &[EquipmentLayer] {
        self.layers.get(layer_type).map_or(&[], Vec::as_slice)
    }
}

pub(crate) const LAYER_HUMANOID: &str = "humanoid";
pub(crate) const LAYER_HUMANOID_LEGGINGS: &str = "humanoid_leggings";
pub(crate) const LAYER_WINGS: &str = "wings";
pub(crate) const LAYER_HORSE_BODY: &str = "horse_body";
pub(crate) const LAYER_NAUTILUS_BODY: &str = "nautilus_body";

const LAYER_TYPES: [&str; 5] = [
    LAYER_HUMANOID,
    LAYER_HUMANOID_LEGGINGS,
    LAYER_WINGS,
    LAYER_HORSE_BODY,
    LAYER_NAUTILUS_BODY,
];

pub(crate) const STACK_PREFIX: &str = "equipment_stack/";

static ASSETS: Reloadable<HashMap<String, EquipmentAsset>> = Reloadable::new(load_equipment_assets);

pub(crate) fn reset() {
    ASSETS.reset();
}

fn equipment_assets() -> Arc<HashMap<String, EquipmentAsset>> {
    ASSETS.get()
}

fn load_equipment_assets() -> HashMap<String, EquipmentAsset> {
    let mut out = HashMap::new();
    let dir = crate::assets_root().join("equipment");
    for path in crate::platform::assets::walk(&dir) {
        let Some(id) = path
            .strip_prefix(&dir)
            .ok()
            .and_then(|relative| relative.to_str())
            .and_then(|relative| relative.strip_suffix(".json"))
        else {
            continue;
        };
        if let Some(asset) =
            crate::platform::assets::read_to_string(&path).and_then(|text| parse_asset(&text))
        {
            out.insert(id.replace('\\', "/"), asset);
        }
    }
    for (namespace, path) in crate::platform::assets::walk_namespaced("equipment") {
        let Some(id) = path
            .strip_prefix("equipment/")
            .and_then(|path| path.strip_suffix(".json"))
        else {
            continue;
        };
        if let Some(asset) = crate::platform::assets::read_namespaced_to_string(&namespace, &path)
            .and_then(|text| parse_asset(&text))
        {
            out.insert(format!("{namespace}:{id}"), asset);
        }
    }
    crate::log_info!("equipment", "{} equipment assets loaded", out.len());
    out
}

fn parse_asset(text: &str) -> Option<EquipmentAsset> {
    let json = serde_json::from_str::<Value>(text).ok()?;
    let layers = json.get("layers");
    let read_layer = |name: &str| -> Vec<EquipmentLayer> {
        let entries = layers.and_then(|l| l.get(name)).and_then(Value::as_array);
        entries
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let texture = identifier::parse(entry.get("texture")?.as_str()?)?;
                Some(EquipmentLayer {
                    texture: asset_id(&texture).to_owned(),
                    dye: entry.get("dyeable").map_or(LayerDye::Plain, |dyeable| {
                        let undyed = dyeable.get("color_when_undyed").and_then(Value::as_i64);
                        LayerDye::Dyeable(undyed.map(|argb| argb as u32 & 0x00FF_FFFF))
                    }),
                    player: entry
                        .get("use_player_texture")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                })
            })
            .collect()
    };
    let trim_overrides = json
        .get("trim_overrides")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let id = |v: Option<&Value>| v.and_then(Value::as_str).map(azalea::Identifier::new);
            let when = entry.get("when")?;
            let found = TrimOverride {
                material: id(when.get("material")),
                pattern: id(when.get("pattern")),
                texture: id(entry.get("texture")),
                palette: id(entry.get("palette")),
            };
            let valid = (found.material.is_some() || found.pattern.is_some())
                && (found.texture.is_some() || found.palette.is_some());
            valid.then_some(found)
        })
        .collect();
    let layers = LAYER_TYPES
        .iter()
        .filter_map(|name| {
            let list = read_layer(name);
            (!list.is_empty()).then(|| ((*name).to_owned(), list))
        })
        .collect();
    Some(EquipmentAsset {
        layers,
        trim_overrides,
    })
}

const DYE: char = '~';

fn sheet_path(layer_type: &str, texture: &str) -> String {
    match texture.split_once(':') {
        Some((namespace, path)) => format!("{namespace}:entity/equipment/{layer_type}/{path}"),
        None => format!("entity/equipment/{layer_type}/{texture}"),
    }
}

pub(crate) fn slot_texture(look: Look, layer_type: &str) -> String {
    let assets = equipment_assets();
    let layers: &[EquipmentLayer] = assets
        .get(look.asset)
        .map_or(&[], |asset| asset.layers(layer_type));
    match layers {
        [] => sheet_path(
            layer_type,
            if layer_type == LAYER_WINGS {
                "elytra"
            } else {
                "iron"
            },
        ),
        [only] if only.dye == LayerDye::Plain => sheet_path(layer_type, &only.texture),
        _ => {
            let takes_dye = layers.iter().any(|layer| layer.dye != LayerDye::Plain);
            match look.dye.filter(|_| takes_dye) {
                Some(rgb) => format!("{STACK_PREFIX}{layer_type}/{}{DYE}{rgb:06x}", look.asset),
                None => format!("{STACK_PREFIX}{layer_type}/{}", look.asset),
            }
        }
    }
}

pub(crate) fn has_layer(look: Look, layer_type: &str) -> bool {
    let Some(asset) = look.asset() else {
        return false;
    };
    equipment_assets().get(asset).is_some_and(|asset| {
        asset
            .layers(layer_type)
            .iter()
            .any(|layer| layer.color(look.dye).is_some())
    })
}

pub(crate) fn has_piece(slot: usize, look: Look) -> bool {
    look.fits() && has_layer(look, slot_layer_type(slot))
}

pub(crate) fn takes_player_texture(look: Look) -> bool {
    equipment_assets()
        .get(look.asset)
        .is_some_and(|asset| matches!(asset.layers(LAYER_WINGS), [only] if only.player))
}

pub(crate) fn stack(rest: &str) -> Option<image::RgbaImage> {
    let (layer_type, name) = rest.split_once('/')?;
    let (asset, dye) = match name.rsplit_once(DYE) {
        Some((asset, hex)) => (asset, Some(u32::from_str_radix(hex, 16).ok()?)),
        None => (name, None),
    };
    let assets = equipment_assets();
    let mut drawn = assets
        .get(asset)?
        .layers(layer_type)
        .iter()
        .filter_map(|layer| Some((layer, layer.color(dye)?)));

    let sheet = |(layer, color): (&EquipmentLayer, u32)| {
        let mut image = crate::entities::open_sheet(&sheet_path(layer_type, &layer.texture))?;
        if layer.dye != LayerDye::Plain {
            tint(&mut image, color);
        }
        Some(image)
    };

    let mut base = sheet(drawn.next()?)?;
    for (layer, color) in drawn {
        let Some(over) = sheet((layer, color)) else {
            crate::log_warn!(
                "equipment",
                "layer not found: {layer_type}/{}",
                layer.texture
            );
            continue;
        };
        let (w, h) = (
            base.width().max(over.width()),
            base.height().max(over.height()),
        );
        base = scaled(base, w, h);
        over_onto(&mut base, &scaled(over, w, h));
    }
    Some(base)
}

fn scaled(image: image::RgbaImage, w: u32, h: u32) -> image::RgbaImage {
    if image.dimensions() == (w, h) {
        return image;
    }
    image::imageops::resize(&image, w, h, image::imageops::FilterType::Nearest)
}

fn tint(image: &mut image::RgbaImage, rgb: u32) {
    let channel = [(rgb >> 16) & 0xFF, (rgb >> 8) & 0xFF, rgb & 0xFF];
    for pixel in image.pixels_mut() {
        for i in 0..3 {
            pixel[i] = ((pixel[i] as u32 * channel[i]) / 255) as u8;
        }
    }
}

fn over_onto(under: &mut image::RgbaImage, over: &image::RgbaImage) {
    for (dst, src) in under.pixels_mut().zip(over.pixels()) {
        let a = src[3] as u32;
        if a == 0 {
            continue;
        }
        if a == 255 {
            *dst = *src;
            continue;
        }
        for i in 0..3 {
            dst[i] = ((src[i] as u32 * a + dst[i] as u32 * (255 - a)) / 255) as u8;
        }
        dst[3] = (a + dst[3] as u32 * (255 - a) / 255).min(255) as u8;
    }
}

fn piece_texture<const SLOT: usize>(st: &EntityState) -> TexturePath {
    slot_texture(st.extras.armor_look[SLOT], slot_layer_type(SLOT)).into()
}

pub(crate) fn slot_layer_type(slot: usize) -> &'static str {
    if slot == 2 {
        LAYER_HUMANOID_LEGGINGS
    } else {
        LAYER_HUMANOID
    }
}

fn trim_texture<const SLOT: usize>(st: &EntityState) -> TexturePath {
    match st.extras.armor_trim[SLOT] {
        Some(trim) => super::trim::texture_name(trim, slot_layer_type(SLOT)).into(),
        None => piece_texture::<SLOT>(st),
    }
}

pub(crate) fn foil<const SLOT: usize>(st: &EntityState) -> bool {
    st.extras.armor_foil[SLOT]
}

type Visible = fn(&EntityState) -> bool;

pub struct ArmorVisibility {
    pieces: [Visible; 4],
    trims: [Visible; 4],
}

pub const FILLED: ArmorVisibility = ArmorVisibility {
    pieces: [filled::<0>, filled::<1>, filled::<2>, filled::<3>],
    trims: [
        filled_trim::<0>,
        filled_trim::<1>,
        filled_trim::<2>,
        filled_trim::<3>,
    ],
};

pub const ADULT: ArmorVisibility = ArmorVisibility {
    pieces: [adult::<0>, adult::<1>, adult::<2>, adult::<3>],
    trims: [
        adult_trim::<0>,
        adult_trim::<1>,
        adult_trim::<2>,
        adult_trim::<3>,
    ],
};

pub const BIG_STAND: ArmorVisibility = ArmorVisibility {
    pieces: [big::<0>, big::<1>, big::<2>, big::<3>],
    trims: [big_trim::<0>, big_trim::<1>, big_trim::<2>, big_trim::<3>],
};

pub const SMALL_STAND: ArmorVisibility = ArmorVisibility {
    pieces: [small::<0>, small::<1>, small::<2>, small::<3>],
    trims: [
        small_trim::<0>,
        small_trim::<1>,
        small_trim::<2>,
        small_trim::<3>,
    ],
};

fn filled_trim<const SLOT: usize>(st: &EntityState) -> bool {
    st.extras.armor_trim[SLOT].is_some() && filled::<SLOT>(st)
}
fn adult_trim<const SLOT: usize>(st: &EntityState) -> bool {
    st.extras.armor_trim[SLOT].is_some() && adult::<SLOT>(st)
}
fn big_trim<const SLOT: usize>(st: &EntityState) -> bool {
    st.extras.armor_trim[SLOT].is_some() && big::<SLOT>(st)
}
fn small_trim<const SLOT: usize>(st: &EntityState) -> bool {
    st.extras.armor_trim[SLOT].is_some() && small::<SLOT>(st)
}

#[inline]
fn filled<const SLOT: usize>(st: &EntityState) -> bool {
    has_piece(SLOT, st.extras.armor_look[SLOT])
}
#[inline]
fn adult<const SLOT: usize>(st: &EntityState) -> bool {
    !st.extras.is_baby && filled::<SLOT>(st)
}
#[inline]
fn big<const SLOT: usize>(st: &EntityState) -> bool {
    !st.extras.small && filled::<SLOT>(st)
}
#[inline]
fn small<const SLOT: usize>(st: &EntityState) -> bool {
    st.extras.small && filled::<SLOT>(st)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(rgba: [u8; 4]) -> image::RgbaImage {
        image::RgbaImage::from_pixel(1, 1, image::Rgba(rgba))
    }

    #[test]
    fn a_dye_multiplies_rgb_and_leaves_alpha_alone() {
        let mut img = pixel([255, 128, 64, 200]);
        tint(&mut img, 0x00A0_6540);
        assert_eq!(img.get_pixel(0, 0).0, [160, 50, 16, 200]);
    }

    #[test]
    fn a_white_dye_changes_nothing() {
        let mut img = pixel([13, 200, 7, 255]);
        tint(&mut img, 0x00FF_FFFF);
        assert_eq!(img.get_pixel(0, 0).0, [13, 200, 7, 255]);
    }

    #[test]
    fn an_opaque_overlay_pixel_replaces_and_a_clear_one_does_not() {
        let mut under = pixel([10, 20, 30, 255]);
        over_onto(&mut under, &pixel([1, 2, 3, 255]));
        assert_eq!(under.get_pixel(0, 0).0, [1, 2, 3, 255]);

        let mut under = pixel([10, 20, 30, 255]);
        over_onto(&mut under, &pixel([1, 2, 3, 0]));
        assert_eq!(under.get_pixel(0, 0).0, [10, 20, 30, 255]);
    }

    #[test]
    fn a_partly_transparent_overlay_pixel_blends_toward_it() {
        let mut under = pixel([0, 0, 0, 255]);
        over_onto(&mut under, &pixel([200, 100, 50, 128]));
        let got = under.get_pixel(0, 0).0;
        assert_eq!([got[0], got[1], got[2]], [100, 50, 25]);
        assert_eq!(got[3], 255);
    }

    fn plain(kind: ItemKind, slot: EquipmentSlot) -> Look {
        Look::of_item(kind, slot)
    }

    #[test]
    fn only_a_layered_or_dyed_asset_takes_a_stack_name() {
        let iron = plain(ItemKind::IronHelmet, EquipmentSlot::Head);
        assert!(!slot_texture(iron, LAYER_HUMANOID).starts_with(STACK_PREFIX));
        assert!(!slot_texture(Look::default(), LAYER_HUMANOID).starts_with(STACK_PREFIX));
        if !equipment_assets().contains_key("leather") {
            return;
        }
        let boots = plain(ItemKind::LeatherBoots, EquipmentSlot::Feet);
        assert_eq!(
            slot_texture(boots, LAYER_HUMANOID),
            format!("{STACK_PREFIX}humanoid/leather")
        );
        let dyed = Look {
            dye: Some(0x00_1234),
            ..boots
        };
        assert_eq!(
            slot_texture(dyed, LAYER_HUMANOID_LEGGINGS),
            format!("{STACK_PREFIX}humanoid_leggings/leather~001234")
        );
        assert_eq!(
            slot_texture(
                Look {
                    dye: Some(1),
                    ..iron
                },
                LAYER_HUMANOID
            ),
            slot_texture(iron, LAYER_HUMANOID)
        );
        let undyed = stack("humanoid/leather").expect("composes");
        assert_eq!(stack("humanoid/leather~a06540").expect("composes"), undyed);
        assert_ne!(stack("humanoid/leather~0000ff").expect("composes"), undyed);
    }

    #[test]
    fn every_vanilla_armour_material_resolves_to_its_equipment_asset() {
        use EquipmentSlot::{Body, Chest, Feet, Head, Legs};
        for (item, slot, asset) in [
            (ItemKind::IronHelmet, Head, Some("iron")),
            (ItemKind::GoldenBoots, Feet, Some("gold")),
            (ItemKind::ChainmailChestplate, Chest, Some("chainmail")),
            (ItemKind::NetheriteLeggings, Legs, Some("netherite")),
            (ItemKind::CopperHelmet, Head, Some("copper")),
            (ItemKind::LeatherBoots, Feet, Some("leather")),
            (ItemKind::TurtleHelmet, Head, Some("turtle_scute")),
            (ItemKind::Elytra, Chest, Some("elytra")),
            (ItemKind::CarvedPumpkin, Head, None),
            (ItemKind::ZombieHead, Head, None),
            (ItemKind::GoldenApple, Head, None),
            (ItemKind::GoldenHorseArmor, Body, Some("gold")),
            (ItemKind::LeatherHorseArmor, Body, Some("leather")),
            (ItemKind::GoldenNautilusArmor, Body, Some("gold")),
        ] {
            assert_eq!(plain(item, slot).asset(), asset, "{item:?}");
            assert_eq!(plain(item, slot).fits(), asset.is_some(), "{item:?}");
        }
    }

    #[test]
    fn a_stacks_own_equippable_names_its_asset() {
        let on = |kind: ItemKind, asset: Option<&str>, slot| {
            let equippable = Equippable {
                slot,
                asset_id: asset.map(azalea::Identifier::new),
                ..Equippable::new()
            };
            ItemStack::from(kind).with_component(equippable)
        };
        let head = EquipmentSlot::Head;
        let suit = on(ItemKind::ChainmailHelmet, Some("carsim:diver"), head);
        assert_eq!(Look::of(&suit, head).asset(), Some("carsim:diver"));
        assert!(Look::of(&suit, head).fits());
        let feet = Look::of(&suit, EquipmentSlot::Feet);
        assert_eq!((feet.asset(), feet.fits()), (Some("carsim:diver"), false));
        assert!(!has_piece(
            3,
            Look::of(
                &on(ItemKind::Paper, Some("iron"), head),
                EquipmentSlot::Feet
            )
        ));
        let paper = on(ItemKind::Paper, Some("minecraft:iron"), head);
        assert_eq!(Look::of(&paper, head).asset(), Some("iron"));
        assert_eq!(
            Look::of(&on(ItemKind::IronHelmet, None, head), head).asset(),
            None
        );
        assert_eq!(
            Look::of(&on(ItemKind::IronHelmet, Some("bad id~"), head), head).asset(),
            None
        );
        assert_eq!(Look::of(&ItemStack::Empty, head), Look::default());

        let dyed = suit.with_component(DyedColor { rgb: 0x00B0_2E26 });
        assert_eq!(Look::of(&dyed, head).dye, Some(0x00B0_2E26));
        let missing = Look {
            asset: "carsim:no_such_asset",
            fits_slot: true,
            dye: None,
        };
        assert!(!has_layer(missing, LAYER_HUMANOID));
    }

    #[test]
    fn a_pack_asset_parses_in_its_own_namespace() {
        let asset = parse_asset(
            r#"{"layers": {
                "humanoid": [
                    {"texture": "carsim:diver"},
                    {"texture": "overlay", "dyeable": {}},
                    {"texture": "minecraft:trim", "dyeable": {"color_when_undyed": -6265536}}
                ],
                "wings": [{"texture": "carsim:glider", "use_player_texture": true}]
            }}"#,
        )
        .expect("parses");
        let [plain, only_dyed, dyeable] = asset.layers(LAYER_HUMANOID) else {
            panic!("three layers");
        };
        assert_eq!(
            sheet_path(LAYER_HUMANOID, &plain.texture),
            "carsim:entity/equipment/humanoid/diver"
        );
        assert_eq!(
            sheet_path(LAYER_HUMANOID, &dyeable.texture),
            "entity/equipment/humanoid/trim"
        );
        assert_eq!(
            (plain.color(None), plain.color(Some(7))),
            (Some(0x00FF_FFFF), Some(0x00FF_FFFF))
        );
        assert_eq!(
            (only_dyed.color(None), only_dyed.color(Some(7))),
            (None, Some(7))
        );
        assert_eq!(
            (dyeable.color(None), dyeable.color(Some(7))),
            (Some(0x00A0_6540), Some(7))
        );
        assert!(asset.layers(LAYER_HUMANOID_LEGGINGS).is_empty());
        assert!(asset.layers(LAYER_WINGS)[0].player && !plain.player);
    }

    #[test]
    fn a_coarse_dye_takes_the_nearest_of_eight_steps() {
        assert_eq!(coarse_dye(0x00A0_6540), 0x0091_6D48);
        assert_eq!(coarse_dye(0x00FF_FFFF), 0x00FF_FFFF);
        assert_eq!(coarse_dye(0x000F_0F0F), 0);
        for channel in 0..=0xFF_u32 {
            assert!(coarse_dye(channel).abs_diff(channel) <= 19, "{channel}");
            assert_eq!(coarse_dye(coarse_dye(channel)), coarse_dye(channel));
        }
    }

    #[test]
    fn a_plain_dye_is_never_rounded() {
        for rgb in 0..=EXACT_DYES as u32 {
            bounded_dye(rgb);
        }
        for dye in DYES {
            assert_eq!(
                bounded_dye(dye.texture_diffuse),
                dye.texture_diffuse,
                "{}",
                dye.name
            );
        }
    }

    #[test]
    fn an_elytra_is_wings_and_not_a_chestplate() {
        if !equipment_assets().contains_key("elytra") {
            return;
        }
        let elytra = plain(ItemKind::Elytra, EquipmentSlot::Chest);
        assert!(has_layer(elytra, LAYER_WINGS));
        assert!(!has_layer(elytra, LAYER_HUMANOID));
        assert!(!has_layer(
            plain(ItemKind::CarvedPumpkin, EquipmentSlot::Head),
            LAYER_HUMANOID
        ));
    }
}
