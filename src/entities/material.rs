use super::*;

pub struct GpuSpec {
    pub model: BakedModel,
}

#[derive(Resource, Default)]
pub struct EntityAssets {
    pub(super) specs: Vec<Option<GpuSpec>>,
    block_meshes: HashMap<BlockRef, Option<BlockModel>>,
    block_meshes_unshaded: bool,
    built_meshes: HashMap<(usize, String), Handle<Mesh>>,
    pub(super) materials: SharedMaterials<MaterialKey, MAX_SHARED_MATERIALS>,
    pub(super) glint_texture: Option<Handle<Image>>,
    pub(super) armor_glint_texture: Option<Handle<Image>>,
    pub(super) lights: crate::renderer::lightmap::LightCells,
}

#[derive(Clone)]
pub(super) struct BlockModel {
    pub(super) mesh: Handle<Mesh>,
    pub(super) blend: Blend,
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct MaterialKey {
    pub(super) texture: Option<AssetId<Image>>,
    mode: u32,
    pub(super) blend: Blend,
    pub(super) depth_bias: i32,
    pub(super) sort_bias: u32,
    pub(super) layering: i8,
    pub(super) cull: bool,
    pub(super) tint: [u32; 4],
    pub(super) levels: (u8, u8),
    pub(super) dirs: [[u32; 3]; 2],
    pub(super) overlay_alpha: u32,
    pub(super) overlay_white: bool,
    pub(super) glint: [u32; 4],
}

impl MaterialKey {
    pub(super) fn new(
        texture: Option<&Handle<Image>>,
        spec: &RenderSpec,
        blend: Blend,
        lit: Lit,
        levels: (u8, u8),
        glint: Vec4,
    ) -> Self {
        MaterialKey {
            texture: texture.map(Handle::id),
            mode: spec.effective_light_mode() as u32,
            blend,
            depth_bias: spec.depth_bias,
            sort_bias: spec.sort_bias.to_bits(),
            layering: spec.layering,
            cull: spec.cull,
            tint: lit.tint.map(f32::to_bits),
            levels,
            dirs: lit.dirs.map(|d| d.to_array().map(f32::to_bits)),
            overlay_alpha: lit.overlay_alpha.to_bits(),
            overlay_white: lit.overlay_white,
            glint: glint.to_array().map(f32::to_bits),
        }
    }
}

const MAX_SHARED_MATERIALS: usize = 4096;

pub(super) fn max_rendered_entities() -> usize {
    static MAX: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *MAX.get_or_init(|| env_entity_cap("MC_MAX_ENTITIES", 10_000))
}

pub(crate) fn env_entity_cap(var: &str, default: usize) -> usize {
    std::env::var(var)
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(default)
}

impl EntityAssets {
    #[cfg_attr(not(cem), allow(unused_variables))]
    pub(super) fn spec(&mut self, idx: usize, name: &'static str, model: &ModelGeom) -> &GpuSpec {
        if self.specs.len() <= idx {
            self.specs.resize_with(idx + 1, || None);
        }
        self.specs[idx].get_or_insert_with(|| {
            let layer = (model.layer)();
            #[cfg(cem)]
            let layer = cem::layer(name, layer);
            GpuSpec {
                model: geom::bake(&layer),
            }
        })
    }

    #[cfg(cem)]
    pub(crate) fn forget_models(&mut self) {
        self.specs.clear();
    }

    pub(super) fn material(
        &mut self,
        texture: Option<Handle<Image>>,
        spec: &RenderSpec,
        lit: Lit,
        levels: (u8, u8),
        glint: Vec4,
        materials: &mut Assets<EntityMaterial>,
    ) -> Handle<EntityMaterial> {
        self.blended_material(texture, spec, spec.blend, lit, levels, glint, materials)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn blended_material(
        &mut self,
        texture: Option<Handle<Image>>,
        spec: &RenderSpec,
        blend: Blend,
        lit: Lit,
        levels: (u8, u8),
        glint: Vec4,
        materials: &mut Assets<EntityMaterial>,
    ) -> Handle<EntityMaterial> {
        let key = MaterialKey::new(texture.as_ref(), spec, blend, lit, levels, glint);
        let glint_texture = if glint.z <= 0.0 {
            None
        } else if crate::renderer::glint::is_armor(glint) {
            self.armor_glint_texture.clone()
        } else {
            self.glint_texture.clone()
        };
        self.materials.get(key, lit, materials, || {
            entity_material(texture, spec, blend, lit).with_glint(glint, glint_texture)
        })
    }

    pub(super) fn item_glint(
        &self,
        glint: bool,
        texture: &Handle<Image>,
        images: &Assets<Image>,
    ) -> Vec4 {
        let glint = glint && self.glint_texture.is_some();
        crate::renderer::glint::scale(glint, Some(texture), images)
    }

    pub(super) fn armor_glint(&self, spec: &RenderSpec, st: &EntityState) -> Vec4 {
        let foil = self.armor_glint_texture.is_some() && (spec.armor_glint)(st);
        if foil {
            crate::renderer::glint::ARMOR
        } else if self.glint_texture.is_some() && (spec.entity_glint)(st) {
            crate::renderer::glint::ENTITY
        } else {
            Vec4::ZERO
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn layer_material(
        &mut self,
        path: &str,
        spec: &RenderSpec,
        blend: Blend,
        lit: Lit,
        levels: (u8, u8),
        glint: Vec4,
        entity_images: &mut EntityImages,
        images: &mut Assets<Image>,
        materials: &mut Assets<EntityMaterial>,
    ) -> Option<(Handle<EntityMaterial>, Handle<Image>)> {
        let texture = entity_images.get(path, images)?;
        let material = self.blended_material(
            Some(texture.clone()),
            spec,
            blend,
            lit,
            levels,
            glint,
            materials,
        );
        Some((material, texture))
    }

    pub(super) fn block_material(
        &mut self,
        spec: &RenderSpec,
        blend: Blend,
        lit: Lit,
        levels: (u8, u8),
        atlas: &Handle<Image>,
        materials: &mut Assets<EntityMaterial>,
    ) -> Handle<EntityMaterial> {
        self.blended_material(
            Some(atlas.clone()),
            spec,
            blend,
            lit,
            levels,
            Vec4::ZERO,
            materials,
        )
    }

    pub(super) fn block_model(
        &mut self,
        block: &BlockRef,
        meshes: &mut Assets<Mesh>,
    ) -> Option<BlockModel> {
        if let Some(cached) = self.block_meshes.get(block) {
            return cached.clone();
        }
        let built = blockmodel::mesh(*block).map(|built| BlockModel {
            mesh: meshes.add(built.mesh),
            blend: built.blend,
        });
        self.block_meshes.insert(*block, built.clone());
        built
    }

    pub(crate) fn block_mesh_keys(&mut self) -> Vec<(BlockRef, AssetId<Mesh>)> {
        self.block_meshes.retain(|_, mesh| mesh.is_some());
        self.block_meshes
            .iter()
            .filter_map(|(block, model)| Some((*block, model.as_ref()?.mesh.id())))
            .collect()
    }

    pub(crate) fn set_block_blend(&mut self, block: &BlockRef, blend: Blend) {
        if let Some(Some(model)) = self.block_meshes.get_mut(block) {
            model.blend = blend;
        }
    }

    pub(crate) fn forget_block_mesh(&mut self, block: &BlockRef) {
        self.block_meshes.remove(block);
    }

    pub(super) fn sync_block_mesh_shade(&mut self, meshes: &mut Assets<Mesh>) {
        let unshaded = !crate::renderer::lighting_enabled();
        if unshaded == self.block_meshes_unshaded {
            return;
        }
        self.block_meshes_unshaded = unshaded;
        for (block, model) in &self.block_meshes {
            let (Some(model), Some(rebuilt)) = (model, blockmodel::mesh(*block)) else {
                continue;
            };
            let _ = meshes.insert(model.mesh.id(), rebuilt.mesh);
        }
    }

    pub(super) fn built_mesh(
        &mut self,
        idx: usize,
        key: &str,
        geom: &BuiltGeom,
        st: &EntityState,
        meshes: &mut Assets<Mesh>,
    ) -> Handle<Mesh> {
        if let Some(cached) = self.built_meshes.get(&(idx, key.to_string())) {
            return cached.clone();
        }
        let handle = meshes.add((geom.build)(st));
        self.built_meshes
            .insert((idx, key.to_string()), handle.clone());
        handle
    }
}

pub(crate) fn repeating_nearest() -> bevy::image::ImageSampler {
    use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::nearest()
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SheetAnimation {
    pub frames: u32,
    pub height: u32,
    pub frametime: u32,
}

static SHEET_ANIMATIONS: std::sync::LazyLock<
    parking_lot::Mutex<HashMap<String, Option<SheetAnimation>>>,
> = std::sync::LazyLock::new(Default::default);

pub(crate) fn reset_sheet_animations() {
    SHEET_ANIMATIONS.lock().clear();
}

pub(crate) fn sheet_animation(path: &str) -> Option<SheetAnimation> {
    let cache = &*SHEET_ANIMATIONS;
    if let Some(known) = cache.lock().get(path) {
        return *known;
    }
    let read = || {
        let png = crate::assets_root().join(format!("textures/{path}.png"));
        let meta = crate::platform::assets::read_to_string(png.with_extension("png.mcmeta"))?;
        let json: serde_json::Value = serde_json::from_str(&meta).ok()?;
        let anim = json.get("animation")?;
        let sheet = crate::platform::assets::open_image(&png).ok()?;
        let (width, sheet_height) = (sheet.width(), sheet.height());
        let num = |key: &str| {
            anim.get(key)
                .and_then(serde_json::Value::as_u64)
                .map(|v| v as u32)
        };
        let height = num("height").unwrap_or(width).max(1);
        Some(SheetAnimation {
            frames: (sheet_height / height).max(1),
            height,
            frametime: num("frametime").unwrap_or(1).max(1),
        })
    };
    let found = read();
    cache.lock().insert(path.to_string(), found);
    found
}

#[derive(Resource, Default)]
pub(crate) struct EntityImages {
    pub(super) nearest: HashMap<String, Option<Handle<Image>>>,
    pub(super) tiled: HashMap<String, Option<Handle<Image>>>,
}

impl EntityImages {
    pub(crate) fn get(&mut self, path: &str, images: &mut Assets<Image>) -> Option<Handle<Image>> {
        self.load(path, false, images)
    }

    #[cfg(feature = "skins")]
    pub(crate) fn provide(&mut self, path: String, handle: Handle<Image>) {
        self.nearest.insert(path, Some(handle));
    }

    #[cfg(cem)]
    pub(crate) fn forget(&mut self, ours: fn(&str) -> bool) {
        self.nearest.retain(|path, _| !ours(path));
        self.tiled.retain(|path, _| !ours(path));
    }

    pub(crate) fn forget_missing(&mut self) {
        self.nearest.retain(|_, image| image.is_some());
        self.tiled.retain(|_, image| image.is_some());
    }

    pub(crate) fn tiled(
        &mut self,
        path: &str,
        images: &mut Assets<Image>,
    ) -> Option<Handle<Image>> {
        self.load(path, true, images)
    }

    pub(super) fn load(
        &mut self,
        path: &str,
        tiled: bool,
        images: &mut Assets<Image>,
    ) -> Option<Handle<Image>> {
        let cache = if tiled {
            &mut self.tiled
        } else {
            &mut self.nearest
        };
        if let Some(cached) = cache.get(path) {
            return cached.clone();
        }
        let handle = load_entity_image(path, images);
        match &handle {
            Some(handle) if tiled => {
                if let Some(mut image) = images.get_mut(handle) {
                    image.sampler = repeating_nearest();
                }
            }
            Some(_) => {}
            None => match path.strip_prefix(crate::entities::render::humanoid::armor::STACK_PREFIX)
            {
                Some(rest) => warn!("equipment stack would not compose: {rest}"),
                None => match path
                    .strip_prefix(crate::entities::render::humanoid::trim::TRIM_PREFIX)
                {
                    Some(rest) => warn!("armour trim sprite not made by any atlas source: {rest}"),
                    None => warn!("entity texture not found: textures/{path}.png"),
                },
            },
        }
        cache.insert(path.to_string(), handle.clone());
        handle
    }
}

pub(crate) fn load_entity_image(path: &str, images: &mut Assets<Image>) -> Option<Handle<Image>> {
    let decoded = decode_entity_texture(path)?;
    let (w, h) = decoded.dimensions();
    let image =
        crate::renderer::rgba_image(w, h, decoded.into_raw(), RenderAssetUsages::RENDER_WORLD);
    let handle = images.add(image);
    let path = path.to_owned();
    crate::renderer::reload::track(&handle, move || decode_entity_texture(&path));
    Some(handle)
}

pub(crate) fn open_sheet(path: &str) -> Option<image::RgbaImage> {
    use crate::platform::assets;
    let image = match path.split_once(':') {
        Some((namespace, path)) => image::load_from_memory(&assets::read_namespaced(
            namespace,
            &format!("textures/{path}.png"),
        )?),
        None => assets::open_image(crate::assets_root().join(format!("textures/{path}.png"))),
    };
    Some(image.ok()?.to_rgba8())
}

const MAX_PATCH_TEXTURES: usize = 4096;

pub(crate) fn patch_texture(id: &azalea_registry::identifier::Identifier) -> Option<&'static str> {
    use crate::util::identifier::{DEFAULT_NAMESPACE, plain_parts, valid_namespace, valid_path};
    use std::collections::BTreeSet;
    static SEEN: parking_lot::Mutex<BTreeSet<&'static str>> =
        parking_lot::Mutex::new(BTreeSet::new());

    let (namespace, path) = (id.namespace(), id.path());
    if !valid_namespace(namespace) || !valid_path(path) || !plain_parts(path) {
        return None;
    }
    let name = match namespace {
        DEFAULT_NAMESPACE => path.to_owned(),
        _ => format!("{namespace}:{path}"),
    };
    keep_name(&mut SEEN.lock(), name, MAX_PATCH_TEXTURES)
}

pub(crate) fn keep_name(
    seen: &mut std::collections::BTreeSet<&'static str>,
    name: String,
    max: usize,
) -> Option<&'static str> {
    if let Some(&known) = seen.get(name.as_str()) {
        return Some(known);
    }
    if seen.len() >= max {
        return None;
    }
    let name: &'static str = Box::leak(name.into_boxed_str());
    seen.insert(name);
    Some(name)
}

pub(crate) fn decode_entity_texture(path: &str) -> Option<image::RgbaImage> {
    #[cfg(cem)]
    if let Some(decoded) = cem::decode(path) {
        return decoded;
    }
    let (path, frame) = match path.rsplit_once('#') {
        Some((sheet, frame)) => (sheet, frame.parse::<u32>().ok()),
        None => (path, None),
    };
    use crate::entities::render::humanoid::{armor, trim};
    let mut decoded = if let Some(rest) = path.strip_prefix(armor::STACK_PREFIX) {
        armor::stack(rest)?
    } else if let Some(rest) = path.strip_prefix(trim::TRIM_PREFIX) {
        trim::permuted(rest)?
    } else if let Some(rest) =
        path.strip_prefix(crate::entities::render::monsters::dragon::DISSOLVE_PREFIX)
    {
        crate::entities::render::monsters::dragon::dissolve(rest)?
    } else {
        open_sheet(path)?
    };
    if let Some(frame) = frame {
        let anim = sheet_animation(path)?;
        let y = (frame % anim.frames) * anim.height;
        decoded =
            image::imageops::crop_imm(&decoded, 0, y, decoded.width(), anim.height).to_image();
    }
    Some(decoded)
}

pub(crate) fn unlit_light_mode(mode: LightMode) -> LightMode {
    match mode {
        LightMode::Cardinal if !crate::renderer::lighting_enabled() => LightMode::Flat,
        mode => mode,
    }
}

#[inline]
pub(crate) fn lit_by(light: crate::renderer::lightmap::CellLight, dirs: [Vec3; 2]) -> Lit {
    Lit {
        tint: [1.0; 4],
        light,
        dirs,
        overlay_alpha: 1.0,
        overlay_white: false,
    }
}

pub(crate) fn relight_unlit(
    materials: &mut Assets<EntityMaterial>,
    handle: &Handle<EntityMaterial>,
    lit: Lit,
    mode: LightMode,
) {
    EntityMaterial::relight(materials, handle, lit);
    let wanted = unlit_light_mode(mode) as u32;
    if materials
        .get(handle)
        .is_some_and(|m| m.params.mode != wanted)
        && let Some(mut material) = materials.get_mut(handle)
    {
        material.params.mode = wanted;
    }
}

pub(super) fn entity_material(
    texture: Option<Handle<Image>>,
    spec: &RenderSpec,
    blend: Blend,
    lit: Lit,
) -> EntityMaterial {
    let (alpha_mode, cutoff) = blend.alpha();
    let mut material = EntityMaterial::new(
        texture,
        spec.effective_light_mode(),
        alpha_mode,
        cutoff,
        lit,
        spec.depth_bias,
    );
    material.sort_bias = spec.sort_bias;
    material.layering = spec.layering;
    material.cull = spec.cull || blend == Blend::Ghost;
    material
}

pub(super) fn layer_tint(spec: &RenderSpec, st: &EntityState, ghost: bool) -> [f32; 4] {
    let mut tint = (spec.tint)(st);
    if ghost {
        tint[3] *= GHOST_ALPHA;
    }
    tint
}

pub(crate) fn light_levels(st: &EntityState) -> (u8, u8) {
    entity_levels(&crate::client::worldsync::light_map().read(), st)
}

pub(crate) fn entity_levels(
    light: &crate::lighting::level::LightMap,
    st: &EntityState,
) -> (u8, u8) {
    if let Some(levels) = st.frozen_light {
        return levels;
    }
    if st.kind == EntityKind::FallingBlock {
        return block_model_levels(light, st);
    }
    if let Some(levels) = pinned_levels(st.extras.brightness_override) {
        return levels;
    }
    use crate::renderer::lightmap::{cell_of, levels_in};
    let eye = [st.pos[0], st.pos[1] + f64::from(st.eye_height), st.pos[2]];
    let (block, sky) = levels_in(light, cell_of(eye));
    (block_light_level(st, block), sky)
}

pub(super) fn pinned_levels(packed: i32) -> Option<(u8, u8)> {
    (packed != -1).then_some((((packed >> 4) & 15) as u8, ((packed >> 20) & 15) as u8))
}

fn block_model_levels(light: &crate::lighting::level::LightMap, st: &EntityState) -> (u8, u8) {
    let x = st.pos[0].floor() as i32;
    let y = (st.pos[1] + f64::from(st.bounding_box_height)).floor() as i32;
    let z = st.pos[2].floor() as i32;
    let cells = [
        (x, y, z),
        (x + 1, y, z),
        (x - 1, y, z),
        (x, y + 1, z),
        (x, y - 1, z),
        (x, y, z + 1),
        (x, y, z - 1),
    ];
    crate::renderer::lightmap::resolved_levels(light.avg_at(&cells))
}

fn block_light_level(st: &EntityState, cell: u8) -> u8 {
    let base = crate::renderer::lightmap::fire_block_light(cell, st.display_fire);
    match st.kind {
        EntityKind::MagmaCube
        | EntityKind::Vex
        | EntityKind::Wither
        | EntityKind::WitherSkull
        | EntityKind::ShulkerBullet
        | EntityKind::Blaze
        | EntityKind::Allay
        | EntityKind::DragonFireball
        | EntityKind::EyeOfEnder
        | EntityKind::Fireball
        | EntityKind::SmallFireball => 15,
        EntityKind::GlowSquid => {
            let glow = glow_squid_light(st.extras.dark_ticks_remaining);
            if glow == 15 { 15 } else { glow.max(base) }
        }
        EntityKind::GlowItemFrame => base.max(5),
        EntityKind::ExperienceOrb => (base + 7).min(15),
        _ => base,
    }
}

pub(super) fn glow_squid_light(dark_ticks: i32) -> u8 {
    let factor = 1.0 - dark_ticks as f32 / 10.0;
    let level = if factor < 0.0 {
        0.0
    } else if factor > 1.0 {
        15.0
    } else {
        factor * 15.0
    };
    level as u8
}
