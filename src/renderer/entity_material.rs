use std::collections::HashMap;
use std::hash::Hash;

use bevy::asset::{Asset, embedded_asset};
use bevy::mesh::{Mesh, MeshVertexBufferLayoutRef};
use bevy::pbr::{Material, MaterialPipeline, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, ColorWrites, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
};
use bevy::shader::{ShaderDefVal, ShaderRef};

use super::dimension::Dimension;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LightMode {
    Cardinal = 0,
    Flat = 1,
    Emissive = 2,
    Text = 3,
    Outline = 4,
    WaterMask = 5,
}

const DIFFUSE_LIGHT: [Vec3; 2] = [Vec3::new(0.2, 1.0, -0.7), Vec3::new(-0.2, 1.0, 0.7)];
const NETHER_DIFFUSE_LIGHT: [Vec3; 2] = [Vec3::new(0.2, 1.0, -0.7), Vec3::new(-0.2, -1.0, 0.7)];

pub fn diffuse_lights(dim: Dimension) -> [Vec3; 2] {
    let pair = match dim {
        Dimension::Nether => NETHER_DIFFUSE_LIGHT,
        _ => DIFFUSE_LIGHT,
    };
    [pair[0].normalize(), pair[1].normalize()]
}

#[derive(Clone, Copy, PartialEq, Debug, ShaderType)]
pub struct EntityParams {
    pub tint: Vec4,
    pub light: Vec4,
    pub light0: Vec4,
    pub light1: Vec4,
    pub light_floor: Vec4,
    pub light_block: Vec4,
    pub light_sky: Vec4,
    pub glint: Vec4,
    pub mode: u32,
}

impl Default for EntityParams {
    fn default() -> Self {
        EntityParams {
            tint: Vec4::ONE,
            light: Vec4::new(1.0, 1.0, 1.0, 0.0),
            light0: DIFFUSE_LIGHT[0].normalize().extend(0.0),
            light1: DIFFUSE_LIGHT[1].normalize().extend(1.0),
            light_floor: Vec4::ZERO,
            light_block: Vec4::ZERO,
            light_sky: Vec4::new(
                1.0,
                1.0,
                1.0,
                if cfg!(feature = "shader_support") {
                    240.0
                } else {
                    0.0
                },
            ),
            glint: Vec4::ZERO,
            mode: LightMode::Cardinal as u32,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Lit {
    pub tint: [f32; 4],
    pub light: super::lightmap::CellLight,
    pub dirs: [Vec3; 2],
    pub overlay_alpha: f32,
    pub overlay_white: bool,
}

impl Lit {
    pub fn full_bright() -> Lit {
        Lit {
            tint: [1.0; 4],
            light: super::lightmap::CellLight::full_bright(),
            dirs: diffuse_lights(Dimension::Overworld),
            overlay_alpha: 1.0,
            overlay_white: false,
        }
    }

    pub fn vertex_lit() -> Lit {
        Lit {
            light: super::lightmap::CellLight {
                floor: [1.0; 3],
                sky: [0.0; 3],
                ..super::lightmap::CellLight::full_bright()
            },
            ..Lit::full_bright()
        }
    }
}

impl EntityParams {
    pub fn new(mode: LightMode, cutoff: f32, lit: Lit) -> EntityParams {
        let mut params = EntityParams {
            light: Vec4::new(1.0, 1.0, 1.0, cutoff),
            mode: mode as u32,
            ..default()
        };
        params.set(lit);
        params
    }

    pub fn set(&mut self, lit: Lit) {
        self.tint = Vec4::from(lit.tint);
        self.light.x = lit.light.color[0];
        self.light.y = lit.light.color[1];
        self.light.z = lit.light.color[2];
        self.light0 = lit.dirs[0].extend(if lit.overlay_white { 1.0 } else { 0.0 });
        self.light1 = lit.dirs[1].extend(lit.overlay_alpha);
        self.light_floor = Vec3::from(lit.light.floor).extend(0.0);
        self.light_block = Vec3::from(lit.light.block).extend(0.0);
        self.light_sky = Vec3::from(lit.light.sky).extend(0.0);
        #[cfg(feature = "shader_support")]
        {
            self.light_block.w = f32::from(lit.light.levels[0]) * 16.0;
            self.light_sky.w = f32::from(lit.light.levels[1]) * 16.0;
        }
    }
}

fn shader() -> ShaderRef {
    super::embedded_shader("renderer/entity.wgsl")
}

#[cfg(feature = "builtin_shaders")]
fn prepass_shader() -> ShaderRef {
    super::embedded_shader("renderer/entity_prepass.wgsl")
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
#[bind_group_data(EntityMaterialKey)]
pub struct EntityMaterial {
    #[texture(0)]
    #[sampler(1)]
    pub texture: Option<Handle<Image>>,
    #[uniform(2)]
    pub params: EntityParams,
    #[texture(3)]
    #[sampler(4)]
    pub glint_texture: Option<Handle<Image>>,
    #[texture(5)]
    pub lightmap: Option<Handle<Image>>,
    pub alpha_mode: AlphaMode,
    pub depth_bias: i32,
    pub sort_bias: f32,
    pub see_through: bool,
    pub layering: i8,
}

#[derive(Copy, Clone, PartialEq, Eq, Hash)]
pub struct EntityMaterialKey {
    depth_bias: i32,
    see_through: bool,
    layering: i8,
    glint: bool,
    fancy: bool,
    water_mask: bool,
    vertex_light: bool,
}

impl From<&EntityMaterial> for EntityMaterialKey {
    fn from(material: &EntityMaterial) -> Self {
        EntityMaterialKey {
            depth_bias: material.depth_bias,
            see_through: material.see_through,
            layering: material.layering,
            glint: material.params.glint.z > 0.0 && material.glint_texture.is_some(),
            fancy: crate::renderer::terrain::builtin_shaders_enabled(),
            water_mask: material.params.mode == LightMode::WaterMask as u32,
            vertex_light: material.lightmap.is_some(),
        }
    }
}

fn layering_def(bias: i8) -> ShaderDefVal {
    let k = 1.0 - bias as f32 / 4096.0;
    ShaderDefVal::UInt("VIEW_LAYERING_BITS".into(), (1.0 / k).to_bits())
}

pub fn light_in_normal(normal: Vec3, block: u8, sky: u8) -> [f32; 3] {
    let packed = u32::from(block.min(15)) << 4 | u32::from(sky.min(15));
    (normal.normalize_or(Vec3::Y) * (packed + 1) as f32).to_array()
}

pub const ALPHA_CUTOUT: f32 = 0.1;

pub const HIDDEN_CUTOFF: f32 = 2.0;

impl EntityParams {
    #[cfg_attr(not(feature = "shader_support"), allow(dead_code))]
    pub fn discards_all(&self) -> bool {
        self.light.w > 1.0
    }
}

impl EntityMaterial {
    pub fn new(
        texture: Option<Handle<Image>>,
        mode: LightMode,
        alpha_mode: AlphaMode,
        cutoff: f32,
        lit: Lit,
        depth_bias: i32,
    ) -> EntityMaterial {
        EntityMaterial {
            texture,
            params: EntityParams::new(mode, cutoff, lit),
            glint_texture: None,
            lightmap: None,
            alpha_mode,
            depth_bias,
            sort_bias: 0.0,
            see_through: false,
            layering: 0,
        }
    }

    pub fn with_glint(mut self, glint: Vec4, texture: Option<Handle<Image>>) -> EntityMaterial {
        self.set_glint(glint, texture);
        self
    }

    pub fn set_glint(&mut self, glint: Vec4, texture: Option<Handle<Image>>) {
        if glint.z > 0.0 && texture.is_some() {
            self.params.glint = glint;
            self.glint_texture = texture;
        } else {
            self.params.glint = Vec4::ZERO;
            self.glint_texture = None;
        }
    }

    pub fn cutout(texture: Option<Handle<Image>>, mode: LightMode, lit: Lit) -> EntityMaterial {
        EntityMaterial::new(
            texture,
            mode,
            AlphaMode::Mask(ALPHA_CUTOUT),
            ALPHA_CUTOUT,
            lit,
            0,
        )
    }

    pub fn relight(
        materials: &mut Assets<EntityMaterial>,
        handle: &Handle<EntityMaterial>,
        lit: Lit,
    ) {
        let Some(material) = materials.get(handle) else {
            return;
        };
        let mut params = material.params;
        params.set(lit);
        if params != material.params
            && let Some(mut material) = materials.get_mut(handle)
        {
            material.params = params;
        }
    }
}

pub struct SharedMaterials<K, const CAP: usize> {
    entries: HashMap<K, (Handle<EntityMaterial>, u64)>,
    epoch: u64,
}

impl<K, const CAP: usize> Default for SharedMaterials<K, CAP> {
    fn default() -> Self {
        SharedMaterials {
            entries: HashMap::default(),
            epoch: 0,
        }
    }
}

impl<K: Hash + Eq, const CAP: usize> SharedMaterials<K, CAP> {
    pub fn begin_frame(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
    }

    pub fn get(
        &mut self,
        key: K,
        lit: Lit,
        materials: &mut Assets<EntityMaterial>,
        build: impl FnOnce() -> EntityMaterial,
    ) -> Handle<EntityMaterial> {
        if let Some((handle, epoch)) = self.entries.get_mut(&key) {
            if *epoch != self.epoch {
                EntityMaterial::relight(materials, handle, lit);
                *epoch = self.epoch;
            }
            return handle.clone();
        }
        if self.entries.len() >= CAP {
            self.entries.clear();
        }
        let handle = materials.add(build());
        self.entries.insert(key, (handle.clone(), self.epoch));
        handle
    }
}

impl Material for EntityMaterial {
    crate::renderer::material_shader_fns!();

    fn alpha_mode(&self) -> AlphaMode {
        self.alpha_mode
    }

    fn depth_bias(&self) -> f32 {
        if self.params.mode == LightMode::WaterMask as u32 {
            f32::NEG_INFINITY
        } else {
            self.sort_bias
        }
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        cfg!(feature = "builtin_shaders")
    }

    #[cfg(feature = "builtin_shaders")]
    fn prepass_vertex_shader() -> ShaderRef {
        prepass_shader()
    }

    #[cfg(feature = "builtin_shaders")]
    fn prepass_fragment_shader() -> ShaderRef {
        prepass_shader()
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        let vertex_layout = layout.0.get_layout(&[
            Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
            Mesh::ATTRIBUTE_NORMAL.at_shader_location(1),
            Mesh::ATTRIBUTE_UV_0.at_shader_location(2),
            Mesh::ATTRIBUTE_COLOR.at_shader_location(3),
        ])?;
        descriptor.vertex.buffers = vec![vertex_layout];
        descriptor.primitive.cull_mode = None;
        if let Some(depth_stencil) = descriptor.depth_stencil.as_mut() {
            depth_stencil.bias.constant = key.bind_group_data.depth_bias;
            if key.bind_group_data.see_through {
                depth_stencil.depth_compare =
                    Some(bevy::render::render_resource::CompareFunction::GreaterEqual);
                descriptor.vertex.shader_defs.push("SEE_THROUGH".into());
                descriptor
                    .vertex
                    .shader_defs
                    .push(super::hand::band_floor_def());
            }
        }
        if key.bind_group_data.layering != 0 && !key.bind_group_data.see_through {
            descriptor
                .vertex
                .shader_defs
                .push(layering_def(key.bind_group_data.layering));
        }
        if key.bind_group_data.fancy {
            descriptor.vertex.shader_defs.push("FANCY_SHADERS".into());
            if let Some(fragment) = descriptor.fragment.as_mut() {
                fragment.shader_defs.push("FANCY_SHADERS".into());
            }
        }
        if key.bind_group_data.glint
            && let Some(fragment) = descriptor.fragment.as_mut()
        {
            fragment.shader_defs.push("ENTITY_GLINT".into());
            fragment.shader_defs.extend(super::glint::shader_defs());
        }
        if key.bind_group_data.vertex_light {
            descriptor.vertex.shader_defs.push("VERTEX_LIGHT".into());
            if let Some(fragment) = descriptor.fragment.as_mut() {
                fragment.shader_defs.push("VERTEX_LIGHT".into());
            }
        }
        if key.bind_group_data.water_mask {
            if let Some(depth_stencil) = descriptor.depth_stencil.as_mut() {
                depth_stencil.depth_write_enabled = Some(true);
            }
            if let Some(fragment) = descriptor.fragment.as_mut() {
                for target in fragment.targets.iter_mut().flatten() {
                    target.write_mask = ColorWrites::empty();
                }
            }
        }
        Ok(())
    }
}

#[derive(Component)]
#[cfg_attr(
    not(lua_mods),
    allow(dead_code, reason = "only a mod's pictures carry it")
)]
pub struct NoPackShadow;

pub struct EntityMaterialPlugin;

impl Plugin for EntityMaterialPlugin {
    fn build(&self, app: &mut App) {
        bevy::shader::load_shader_library!(app, "vanilla_fog.wgsl");
        super::glint::build(app);
        embedded_asset!(app, "entity.wgsl");
        #[cfg(feature = "builtin_shaders")]
        embedded_asset!(app, "entity_prepass.wgsl");
        app.add_plugins(MaterialPlugin::<EntityMaterial>::default());
        crate::renderer::reload::touch_on_reload::<EntityMaterial>(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mix(light: [f32; 2]) -> f32 {
        let clamped = [light[0].max(0.0), light[1].max(0.0)];
        (1.0f32).min((clamped[0] + clamped[1]) * 0.6 + 0.4)
    }

    fn dots(normal: Vec3, dirs: [Vec3; 2]) -> [f32; 2] {
        [dirs[0].dot(normal), dirs[1].dot(normal)]
    }

    #[test]
    fn the_top_of_a_mob_is_lit_and_its_underside_is_not() {
        let dirs = diffuse_lights(Dimension::Overworld);
        assert_eq!(mix(dots(Vec3::Y, dirs)), 1.0);
        assert_eq!(mix(dots(Vec3::NEG_Y, dirs)), 0.4);
    }

    #[test]
    fn the_sides_of_a_mob_match_across_each_axis() {
        let dirs = diffuse_lights(Dimension::Overworld);
        let north = mix(dots(Vec3::NEG_Z, dirs));
        let south = mix(dots(Vec3::Z, dirs));
        let east = mix(dots(Vec3::X, dirs));
        let west = mix(dots(Vec3::NEG_X, dirs));
        assert!((north - south).abs() < 1e-6, "{north} vs {south}");
        assert!((east - west).abs() < 1e-6, "{east} vs {west}");
        for side in [north, east] {
            assert!((0.4..1.0).contains(&side), "{side}");
        }
    }

    #[test]
    fn the_nether_lights_the_underside_of_a_mob() {
        let dirs = diffuse_lights(Dimension::Nether);
        let below = mix(dots(Vec3::NEG_Y, dirs));
        assert!(below > 0.4, "{below}");
        assert!(below < mix(dots(Vec3::Y, diffuse_lights(Dimension::Overworld))));
    }

    #[test]
    fn the_end_lights_like_the_overworld() {
        assert_eq!(
            diffuse_lights(Dimension::End),
            diffuse_lights(Dimension::Overworld)
        );
    }
}
