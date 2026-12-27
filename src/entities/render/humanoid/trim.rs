use std::collections::{BTreeSet, HashMap};

use azalea_core::registry_holder::RegistryHolder;
use azalea_inventory::components::Trim;
use parking_lot::Mutex;
use serde_json::Value;

pub(crate) const TRIM_PREFIX: &str = "armor_trim/";

const FIELD: char = ';';

const DECAL: &str = "decal";

pub(crate) fn resolve(
    stack: &azalea_inventory::ItemStack,
    asset: &str,
    registries: Option<&RegistryHolder>,
) -> Option<&'static str> {
    use azalea_registry::{DataRegistry, Holder};

    let trim = stack.get_component::<Trim>()?;
    let (material_key, palette) = match &trim.material {
        Holder::Direct(material) => (None, material.palette_id.clone()),
        Holder::Reference(material) => {
            let (name, entry) =
                registry_entry(registries?, "trim_material", material.protocol_id())?;
            let palette = match entry {
                Some(entry) => entry.string("palette_id")?.to_str().into_owned(),
                None => {
                    let json = (name.namespace() == "minecraft")
                        .then(|| crate::util::datapack::entry("trim_material", name.path()))??;
                    json.get("palette_id")?.as_str()?.to_owned()
                }
            };
            (Some(name), azalea::Identifier::new(palette))
        }
    };
    let (pattern_key, texture, decal) = match &trim.pattern {
        Holder::Direct(pattern) => (None, pattern.asset_id.clone(), pattern.decal),
        Holder::Reference(pattern) => {
            let (name, entry) = registry_entry(registries?, "trim_pattern", pattern.protocol_id())?;
            let (asset_id, decal) = entry
                .and_then(|entry| {
                    let asset_id = entry.string("asset_id")?.to_str().into_owned();
                    Some((
                        asset_id,
                        entry.byte("decal").is_some_and(|decal| decal != 0),
                    ))
                })
                .or_else(|| {
                    let json = (name.namespace() == "minecraft")
                        .then(|| crate::util::datapack::entry("trim_pattern", name.path()))??;
                    let asset_id = json.get("asset_id")?.as_str()?.to_owned();
                    let decal = json.get("decal").and_then(Value::as_bool).unwrap_or(false);
                    Some((asset_id, decal))
                })?;
            (Some(name), azalea::Identifier::new(asset_id), decal)
        }
    };
    if !names_file(&texture) || !names_file(&palette) {
        return None;
    }
    let holder =
        |key: Option<&azalea::Identifier>| key.map(ToString::to_string).unwrap_or_default();
    let (material, pattern) = (holder(material_key), holder(pattern_key));
    let decal = if decal { DECAL } else { "" };
    static SEEN: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let key = format!(
        "{texture}{FIELD}{palette}{FIELD}{asset}{FIELD}{material}{FIELD}{pattern}{FIELD}{decal}"
    );
    crate::entities::keep_name(&mut SEEN.lock(), key, MAX_TRIMS)
}

const MAX_TRIMS: usize = 4096;

fn names_file(id: &azalea::Identifier) -> bool {
    use crate::util::identifier::{plain_parts, valid_namespace, valid_path};
    valid_namespace(id.namespace()) && valid_path(id.path()) && plain_parts(id.path())
}

pub(crate) fn registry_entry<'a>(
    registries: &'a RegistryHolder,
    registry: &str,
    protocol_id: u32,
) -> Option<(
    &'a azalea::Identifier,
    Option<&'a simdnbt::owned::NbtCompound>,
)> {
    let (name, data) = registries
        .extra
        .get(&azalea::Identifier::new(registry))?
        .map
        .get_index(protocol_id as usize)?;
    Some((name, (!data.is_empty()).then_some(data)))
}

pub(crate) fn texture_name(trim: &str, layer_type: &str) -> String {
    format!("{TRIM_PREFIX}{layer_type}/{trim}")
}

fn under(folder: &str, id: &azalea::Identifier) -> String {
    match id.namespace() {
        "minecraft" => format!("{folder}/{}", id.path()),
        namespace => format!("{namespace}:{folder}/{}", id.path()),
    }
}

fn metadata(texture: &str) -> Option<Value> {
    use crate::platform::assets;
    let bytes: std::borrow::Cow<'static, [u8]> = match texture.split_once(':') {
        Some((namespace, path)) => {
            assets::read_namespaced_metadata(namespace, &format!("textures/{path}.png"))?.into()
        }
        None => {
            assets::read_metadata(crate::assets_root().join(format!("textures/{texture}.png")))?
        }
    };
    serde_json::from_slice(assets::skip_bom(&bytes)).ok()
}

pub(crate) fn permuted(rest: &str) -> Option<image::RgbaImage> {
    let (layer_type, key) = rest.split_once('/')?;
    let fields: [&str; 6] = key.split(FIELD).collect::<Vec<_>>().try_into().ok()?;
    let [texture, palette, asset, material, pattern, decal] = fields;
    let holder = |key: &str| (!key.is_empty()).then(|| azalea::Identifier::new(key));
    let over =
        super::armor::trim_override(asset, holder(material).as_ref(), holder(pattern).as_ref());
    let (over_texture, palette) =
        over.unwrap_or_else(|| (None, Some(azalea::Identifier::new(palette))));
    let texture = over_texture.unwrap_or_else(|| azalea::Identifier::new(texture));
    let image = sprite(layer_type, &texture, palette.as_ref())?;
    if decal != DECAL {
        return Some(image);
    }
    match super::armor::stack(&format!("{layer_type}/{asset}")) {
        Some(base) => Some(mask_decal(image, &base)),
        None => Some(image),
    }
}

fn mask_decal(sprite: image::RgbaImage, base: &image::RgbaImage) -> image::RgbaImage {
    let cutoff = crate::renderer::entity_material::ALPHA_CUTOUT;
    let (bw, bh) = base.dimensions();
    if bw == 0 || bh == 0 {
        return sprite;
    }
    let (w, h) = (sprite.width().max(bw), sprite.height().max(bh));
    let mut sprite = if (w, h) == sprite.dimensions() {
        sprite
    } else {
        image::imageops::resize(&sprite, w, h, image::imageops::FilterType::Nearest)
    };
    let at = |i: u32, size: u32, other: u32| {
        (((2 * u64::from(i) + 1) * u64::from(other)) / (2 * u64::from(size))) as u32
    };
    for (x, y, pixel) in sprite.enumerate_pixels_mut() {
        let under = base.get_pixel(at(x, w, bw).min(bw - 1), at(y, h, bh).min(bh - 1));
        if f32::from(under[3]) / 255.0 < cutoff {
            pixel[3] = 0;
        }
    }
    sprite
}

fn sprite(
    layer_type: &str,
    texture: &azalea::Identifier,
    palette: Option<&azalea::Identifier>,
) -> Option<image::RgbaImage> {
    let base = under(&format!("trims/entity/{layer_type}"), texture);
    let mut image = crate::entities::open_sheet(&base)?;
    let Some(palette) = palette else {
        return Some(image);
    };
    let Some(mapping) = palette_mapping(&base, palette) else {
        return Some(image);
    };
    for pixel in image.pixels_mut() {
        let alpha = pixel[3];
        if alpha == 0 {
            continue;
        }
        let rgb = [pixel[0], pixel[1], pixel[2]];
        let value = mapping
            .get(&rgb)
            .copied()
            .unwrap_or([rgb[0], rgb[1], rgb[2], 255]);
        let alpha = (u32::from(alpha) * u32::from(value[3]) / 255) as u8;
        pixel.0 = [value[0], value[1], value[2], alpha];
    }
    Some(image)
}

fn palette_mapping(base: &str, target: &azalea::Identifier) -> Option<HashMap<[u8; 3], [u8; 4]>> {
    let meta = metadata(base)?;
    let base_palette = azalea::Identifier::new(meta.get("palette")?.get("base_palette")?.as_str()?);
    let keys = crate::entities::open_sheet(&under("palettes", &base_palette))?;
    let values = crate::entities::open_sheet(&under("palettes", target))?;
    if keys.len() != values.len() {
        crate::log_warn!(
            "equipment",
            "palette {target} does not match {base_palette}"
        );
        return None;
    }
    let mut mapping = HashMap::new();
    for (key, value) in keys.pixels().zip(values.pixels()) {
        if key[3] != 0 {
            mapping.insert([key[0], key[1], key[2]], value.0);
        }
    }
    Some(mapping)
}

pub(crate) fn cut_over(base: &mut image::RgbaImage, trim: &image::RgbaImage) {
    let cutoff = crate::renderer::entity_material::ALPHA_CUTOUT;
    for (dst, src) in base.pixels_mut().zip(trim.pixels()) {
        if f32::from(src[3]) / 255.0 >= cutoff {
            *dst = *src;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_texture_id_keeps_its_namespace() {
        let id = azalea::Identifier::new;
        assert_eq!(
            under("palettes", &id("minecraft:trim/iron")),
            "palettes/trim/iron"
        );
        assert_eq!(under("palettes", &id("trim/iron")), "palettes/trim/iron");
        assert_eq!(
            under("palettes", &id("carsim:trim/rust")),
            "carsim:palettes/trim/rust"
        );
    }

    #[test]
    fn an_id_that_leaves_its_folder_names_no_file() {
        let id = azalea::Identifier::new;
        assert!(names_file(&id("minecraft:trim/iron")));
        assert!(names_file(&id("carsim:rust")));
        for bad in [
            "minecraft:../../secret",
            "carsim:a/../b",
            "carsim:/etc",
            "carsim:a;b",
            "..:a",
        ] {
            assert!(!names_file(&id(bad)), "{bad}");
        }
    }

    #[test]
    fn a_vanilla_trim_sprite_recolours() {
        if crate::entities::open_sheet("palettes/trim_base").is_none() {
            return;
        }
        let trim = |asset: &str, palette: &str| {
            permuted(&format!(
                "humanoid_leggings/minecraft:sentry;{palette};{asset};minecraft:iron;minecraft:sentry;"
            ))
        };
        let image = trim("diamond", "minecraft:trim/iron").expect("recolours");
        let base = crate::entities::open_sheet("trims/entity/humanoid_leggings/sentry")
            .expect("base sheet");
        assert_eq!(image.dimensions(), base.dimensions());
        assert_ne!(image, base);
        assert_eq!(
            trim("iron", "minecraft:trim/iron"),
            trim("diamond", "minecraft:trim/iron_darker")
        );
        assert_ne!(trim("iron", "minecraft:trim/iron"), Some(image));
        let none = trim("diamond", "minecraft:trim/no_such_material").expect("sheet");
        assert_eq!(none, base);
        assert!(
            permuted("humanoid/minecraft:no_such_pattern;minecraft:trim/iron;diamond;;;").is_none()
        );
    }

    #[test]
    fn the_cutout_keeps_a_texel_at_the_threshold_and_drops_one_below() {
        let mut base = image::RgbaImage::from_pixel(2, 1, image::Rgba([1, 2, 3, 255]));
        let mut trim = image::RgbaImage::new(2, 1);
        trim.put_pixel(0, 0, image::Rgba([9, 9, 9, 26]));
        trim.put_pixel(1, 0, image::Rgba([9, 9, 9, 25]));
        cut_over(&mut base, &trim);
        assert_eq!(base.get_pixel(0, 0).0, [9, 9, 9, 26]);
        assert_eq!(base.get_pixel(1, 0).0, [1, 2, 3, 255]);
    }

    #[test]
    fn a_decal_is_cut_to_the_texels_its_base_keeps() {
        let red = image::Rgba([200, 0, 0, 255]);
        let kept = image::Rgba([0, 0, 0, 26]);
        let dropped = image::Rgba([0, 0, 0, 25]);

        let mut base = image::RgbaImage::from_pixel(2, 1, kept);
        base.put_pixel(1, 0, dropped);
        let out = mask_decal(image::RgbaImage::from_pixel(2, 1, red), &base);
        assert_eq!(out.dimensions(), (2, 1));
        assert_eq!(out.get_pixel(0, 0).0, red.0);
        assert_eq!(out.get_pixel(1, 0)[3], 0);

        let out = mask_decal(image::RgbaImage::from_pixel(4, 2, red), &base);
        assert_eq!(out.dimensions(), (4, 2));
        for y in 0..2 {
            assert_eq!(out.get_pixel(0, y).0, red.0);
            assert_eq!(out.get_pixel(1, y).0, red.0);
            assert_eq!(out.get_pixel(2, y)[3], 0);
            assert_eq!(out.get_pixel(3, y)[3], 0);
        }

        let mut base = image::RgbaImage::from_pixel(4, 2, kept);
        base.put_pixel(0, 0, dropped);
        let out = mask_decal(image::RgbaImage::from_pixel(2, 1, red), &base);
        assert_eq!(out.dimensions(), (4, 2));
        assert_eq!(out.get_pixel(0, 0)[3], 0);
        for (x, y) in [(1, 0), (0, 1), (1, 1), (3, 1)] {
            assert_eq!(out.get_pixel(x, y).0, red.0);
        }

        let base = image::RgbaImage::from_pixel(1, 1, kept);
        let out = mask_decal(image::RgbaImage::new(1, 1), &base);
        assert_eq!(out.get_pixel(0, 0)[3], 0);
    }
}
