#[cfg(feature = "builtin_shaders")]
macro_rules! material_no_prepass_no_shadows {
    () => {
        fn enable_prepass() -> bool {
            false
        }

        fn enable_shadows() -> bool {
            false
        }
    };
}
#[cfg(feature = "builtin_shaders")]
pub(crate) use material_no_prepass_no_shadows;

pub mod anim;
mod atlas;
#[cfg(feature = "animated_textures")]
pub(crate) mod atlas_anim;
pub(crate) mod atlas_meta;
#[cfg(feature = "benchmark_feature")]
pub(crate) mod benchmark;
mod biome_blend;
pub mod clouds;
pub mod dimension;
mod empty_mesh;
pub(crate) mod endflash;
pub(crate) mod entity_draw;
pub mod entity_material;
pub mod environment;
pub mod esp_material;
pub(crate) mod fog;
pub mod frame_view;
pub mod framerate;
#[cfg(lua_mods)]
mod ghosts;
#[cfg(all(feature = "opengl", feature = "builtin_shaders"))]
mod gl_shadow_patch;
pub(crate) mod glint;
pub mod gpu_guard;
pub mod hand;
pub mod input;
pub mod intent;
pub mod item_activation;
#[cfg(feature = "animated_textures")]
pub(crate) mod item_anim;
pub mod item_assets;
pub mod lighter;
pub mod lightmap;
#[cfg(feature = "render_lod")]
pub mod lod;
pub mod maps;
mod mesh;
#[cfg(lua_mods)]
pub mod mod_capture;
pub mod occlusion;
mod occupancy;
pub mod origin;
pub mod outline;
pub mod overlays;
#[cfg(feature = "shader_support")]
pub mod packdraw;
#[cfg(feature = "shader_support")]
pub mod packvertex;
pub mod panorama;
pub mod player_model;
pub mod post;
#[cfg(feature = "post_effects")]
pub(crate) mod post_effect;
pub mod reload;
pub(crate) mod scene_layer;
#[cfg(not(target_arch = "wasm32"))]
pub mod scene_pass;
mod screenshot;
pub mod skin;
pub mod sky;
pub mod ssaa;
pub mod systems;
pub mod terrain;
pub mod terrain_pool;
pub mod timeline;
pub mod visgraph;
#[cfg(target_arch = "wasm32")]
pub mod warmup;
pub mod weather;
pub mod world_border;
pub mod world_draw;
#[cfg(lua_mods)]
pub mod world_images;
pub mod world_text;

pub use anim::{AnimInput, Armor, HeldItem, HumanoidAnim};
pub use atlas::{
    AtlasGrid, AtlasTables, MeshTiles, SpriteTile, Sprites, Textures, build_block_atlas,
    placeholder_atlas,
};
pub(crate) use atlas::{is_foreign_sprite, is_fully_opaque};
pub use biome_blend::{BiomeBlend, blend_cell};
pub use frame_view::{FrameView, FrameViewSystems};
pub use mesh::{
    MeshBuf, biome_blend_enabled, build_section_mesh, fake_air_pocket, lighting_enabled,
    set_biome_blend, set_cutout_leaves, set_fake_air_pocket, set_lighting_enabled,
    set_smooth_lighting,
};
#[cfg(target_arch = "wasm32")]
pub use mesh::{cutout_leaves_enabled, smooth_lighting_enabled};
pub use occupancy::{Beyond, Occupancy};
pub use origin::RenderOrigin;
pub use systems::{Shared, run};

use bevy::render::render_resource::{BlendComponent, BlendFactor, BlendOperation, BlendState};

#[derive(bevy::ecs::schedule::SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CameraPinnedMeshes;

pub const TILE_PX: u32 = 16;

pub fn embedded_path(path: &str) -> String {
    let crate_name = module_path!().split(':').next().unwrap_or("torch_client");
    format!("embedded://{crate_name}/{path}")
}

pub(crate) fn embed_shader(app: &mut bevy::app::App, path: &str, source: &str) {
    let source: String = source
        .lines()
        .map(|line| {
            let dropped =
                cfg!(not(feature = "builtin_shaders")) && line.starts_with("#import bevy_pbr");
            if dropped {
                "\n".to_owned()
            } else {
                format!("{line}\n")
            }
        })
        .collect();
    let path = embedded_path(path);
    app.world_mut()
        .resource_mut::<bevy::asset::io::embedded::EmbeddedAssetRegistry>()
        .insert_asset(
            std::path::PathBuf::new(),
            std::path::Path::new(path.trim_start_matches("embedded://")),
            source.into_bytes(),
        );
}

#[cfg(feature = "builtin_shaders")]
pub fn embedded_shader(path: &str) -> bevy::shader::ShaderRef {
    bevy::shader::ShaderRef::Path(embedded_path(path).into())
}

pub(crate) const fn blend(
    src_color: BlendFactor,
    dst_color: BlendFactor,
    src_alpha: BlendFactor,
    dst_alpha: BlendFactor,
) -> BlendState {
    const fn add(src_factor: BlendFactor, dst_factor: BlendFactor) -> BlendComponent {
        BlendComponent {
            src_factor,
            dst_factor,
            operation: BlendOperation::Add,
        }
    }
    BlendState {
        color: add(src_color, dst_color),
        alpha: add(src_alpha, dst_alpha),
    }
}

pub(crate) fn rgba_image(
    width: u32,
    height: u32,
    data: Vec<u8>,
    usage: bevy::asset::RenderAssetUsages,
) -> bevy::image::Image {
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

    let mut image = bevy::image::Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        usage,
    );
    image.sampler = bevy::image::ImageSampler::nearest();
    image
}

#[derive(Clone, Debug)]
pub enum BlockGeom {
    Model(std::sync::Arc<crate::blocks::BakedBlock>),
    Fluid {
        amount: u8,
        still: SpriteTile,
        flow: SpriteTile,
        lava: bool,
    },
}

pub fn fluid_surface(amount: u8) -> f32 {
    amount as f32 / 9.0
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum TintKind {
    #[default]
    None,
    Grass,
    Foliage,
    DryFoliage,
    Redstone(u8),
    Stem(u8),
    Water,
}

#[derive(Clone)]
pub struct RenderedBlock {
    pub geom: BlockGeom,
    pub is_solid: bool,
    pub waterlogged: bool,
    pub full_cube: bool,
    pub cull_all: bool,
    pub emission: u8,
    pub emissive: bool,
    pub cull_group: u32,
    pub tint_kind: TintKind,
    pub offset: crate::blocks::rand::ShapeOffset,
    #[cfg(feature = "builtin_shaders")]
    pub sways: bool,
    #[cfg(feature = "shader_support")]
    pub state: u16,
    pub translucent: bool,
}

pub struct PendingSection {
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub sec_y: i32,
    pub opaque: MeshBuf,
    pub water: MeshBuf,
    pub vis: visgraph::VisibilitySet,
}

#[derive(bevy::prelude::States, Default, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppState {
    #[default]
    Menu,
    InGame,
}
