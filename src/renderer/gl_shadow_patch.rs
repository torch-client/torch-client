use bevy::asset::AssetEventSystems;
use bevy::prelude::*;
use bevy::shader::{Shader, ShaderImport, Source};

const MODULE: &str = "bevy_pbr::shadow_sampling";

const LEVEL_CALL: &str = "    return textureSampleCompareLevel(
        view_bindings::point_shadow_textures,
        view_bindings::point_shadow_textures_comparison_sampler,";

const IMPLICIT_CALL: &str = "    return textureSampleCompare(
        view_bindings::point_shadow_textures,
        view_bindings::point_shadow_textures_comparison_sampler,";

pub struct GlShadowPatchPlugin;

impl Plugin for GlShadowPatchPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            patch_point_shadow_sampling.after(AssetEventSystems),
        );
    }
}

fn patch_point_shadow_sampling(
    mut events: MessageReader<AssetEvent<Shader>>,
    mut shaders: ResMut<Assets<Shader>>,
) {
    for event in events.read() {
        let (AssetEvent::Added { id } | AssetEvent::Modified { id }) = *event else {
            continue;
        };
        let Some(shader) = shaders.get(id) else {
            continue;
        };
        if !matches!(&shader.import_path, ShaderImport::Custom(path) if path == MODULE) {
            continue;
        }
        let Source::Wgsl(source) = &shader.source else {
            continue;
        };
        if !source.contains(LEVEL_CALL) {
            if !source.contains(IMPLICIT_CALL) {
                crate::log_warn!(
                    "render",
                    "{MODULE}: point shadow call not found, left unpatched"
                );
            }
            continue;
        }
        let patched = source.replacen(LEVEL_CALL, IMPLICIT_CALL, 1);
        if let Some(shader) = shaders.get_mut_untracked(id) {
            shader.source = Source::Wgsl(patched.into());
        }
        crate::log_info!(
            "render",
            "{MODULE}: point shadows sampled without an explicit level (OpenGL ES)"
        );
    }
}
