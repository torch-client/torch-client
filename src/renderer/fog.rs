use bevy::prelude::*;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};

#[derive(Component, ExtractComponent, Clone, Copy)]
#[cfg_attr(feature = "builtin_shaders", require(bevy::pbr::DistanceFog))]
pub(crate) struct WorldFog {
    pub color: Color,
    pub environmental: (f32, f32),
    pub render: (f32, f32),
    pub edge: f32,
}

pub(super) struct WorldFogPlugin;

impl Plugin for WorldFogPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(ExtractComponentPlugin::<WorldFog>::default());
        #[cfg(feature = "builtin_shaders")]
        app.add_systems(PostUpdate, mirror);
    }
}

#[cfg(feature = "builtin_shaders")]
fn mirror(mut cameras: Query<(&WorldFog, &mut bevy::pbr::DistanceFog), Changed<WorldFog>>) {
    for (fog, mut bevys) in &mut cameras {
        bevys.color = fog.color;
        bevys.falloff = bevy::pbr::FogFalloff::Linear {
            start: fog.render.0,
            end: fog.render.1,
        };
        bevys.directional_light_color =
            Color::linear_rgba(fog.environmental.0, fog.environmental.1, fog.edge, 0.0);
    }
}
