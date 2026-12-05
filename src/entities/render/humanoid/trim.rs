use std::collections::HashMap;

use azalea_core::registry_holder::RegistryHolder;
use azalea_inventory::components::Trim;
use serde_json::Value;

pub(crate) const TRIM_PREFIX: &str = "armor_trim/";

const DECAL: char = '+';

const PALETTE: char = '@';

pub(crate) fn resolve(
    stack: &azalea_inventory::ItemStack,
    item: &str,
    registries: Option<&RegistryHolder>,
) -> Option<&'static str> {
    use azalea_registry::{DataRegistry, Holder};

    let trim = stack.get_component::<Trim>()?;
    let asset = super::armor::equipment_asset(Some(item));
    let (material_key, palette) = match &trim.material {
        Holder::Direct(material) => (None, material.palette_id.clone()),
        Holder::Reference(material) => {
            let (name, entry) = entry(registries?, "trim_material", material.protocol_id())?;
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
            let (name, entry) = entry(registries?, "trim_pattern", pattern.protocol_id())?;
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
    let (texture, palette) = match super::armor::trim_override(asset, material_key, pattern_key) {
        Some((over_texture, over_palette)) => (over_texture.unwrap_or(texture), over_palette),
        None => (texture, Some(palette)),
    };
    let mut key = format!("{}:{}", texture.namespace(), texture.path());
    if let Some(palette) = palette {
        key.push(PALETTE);
        key.push_str(&format!("{}:{}", palette.namespace(), palette.path()));
    }
    if decal {
        key.push(DECAL);
        key.push_str(asset);
    }
    Some(crate::util::intern(key))
}

fn entry<'a>(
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

fn open(id: &str) -> Option<image::RgbaImage> {
    let file = crate::assets_root().join(format!("textures/{id}.png"));
    crate::platform::assets::open_image(&file)
        .ok()
        .map(|img| img.to_rgba8())
}

pub(crate) fn permuted(rest: &str) -> Option<image::RgbaImage> {
    let (layer_type, trim) = rest.split_once('/')?;
    let Some((trim, asset)) = trim.rsplit_once(DECAL) else {
        return sprite(layer_type, trim);
    };
    let image = sprite(layer_type, trim)?;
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

fn sprite(layer_type: &str, trim: &str) -> Option<image::RgbaImage> {
    let (texture, palette) = match trim.split_once(PALETTE) {
        Some((texture, palette)) => (texture, Some(palette)),
        None => (trim, None),
    };
    let (namespace, name) = texture.split_once(':')?;
    if namespace != "minecraft" {
        return None;
    }
    let base = format!("trims/entity/{layer_type}/{name}");
    let mut image = open(&base)?;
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

fn palette_mapping(base: &str, palette: &str) -> Option<HashMap<[u8; 3], [u8; 4]>> {
    let meta = crate::platform::assets::read_to_string(
        crate::assets_root().join(format!("textures/{base}.png.mcmeta")),
    )?;
    let meta = serde_json::from_str::<Value>(&meta).ok()?;
    let base_palette = azalea::Identifier::new(meta.get("palette")?.get("base_palette")?.as_str()?);
    let target = azalea::Identifier::new(palette);
    if base_palette.namespace() != "minecraft" || target.namespace() != "minecraft" {
        return None;
    }
    let keys = open(&format!("palettes/{}", base_palette.path()))?;
    let values = open(&format!("palettes/{}", target.path()))?;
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
    fn a_vanilla_trim_sprite_recolours() {
        if open("palettes/trim_base").is_none() {
            return;
        }
        let image =
            permuted("humanoid_leggings/minecraft:sentry@minecraft:trim/iron").expect("recolours");
        let base = open("trims/entity/humanoid_leggings/sentry").expect("base sheet");
        assert_eq!(image.dimensions(), base.dimensions());
        assert_ne!(image, base);
        assert!(permuted("humanoid/minecraft:sentry@minecraft:trim/iron_darker").is_some());
        let none = permuted("humanoid_leggings/minecraft:sentry@minecraft:trim/no_such_material")
            .expect("sheet");
        assert_eq!(none, base);
        assert!(permuted("humanoid/minecraft:no_such_pattern@minecraft:trim/iron").is_none());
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
