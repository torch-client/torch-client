macro_rules! gpu_label {
    ($s:literal) => {
        concat!("shaderpack ", $s)
    };
}

mod compile;
mod depthcopy;
mod entities;
mod formats;
mod frame;
mod fullscreen;
#[cfg(gl_backend)]
mod glcopy;
mod images;
mod inputs;
mod install;
mod loading;
mod mipmaps;
#[cfg(feature = "native_shaders")]
mod native;
mod node;
mod packatlas;
mod pipelines;
mod plan;
#[cfg(gl_backend)]
pub(crate) mod rawviews;
mod sources;
mod takeover;
mod targets;
mod uniforms;
mod usage;

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bevy::core_pipeline::{Core3d, Core3dSystems};
use bevy::image::Image;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::renderer::RenderDevice;
use bevy::render::{ExtractSchedule, Render, RenderApp, RenderSystems};

use crate::platform::time::Instant;

pub(crate) const GPU_LABEL: &str = "shaderpack";

static HAND_TAKEN: AtomicBool = AtomicBool::new(false);

pub(crate) fn hand_taken() -> bool {
    HAND_TAKEN.load(Ordering::Acquire)
}

static CURRENT_GENERATION: AtomicU32 = AtomicU32::new(0);

fn set_current_generation(generation: u32) {
    CURRENT_GENERATION.store(generation, Ordering::Release);
}

pub(super) fn pipeline_label(generation: u32, rest: std::fmt::Arguments) -> String {
    format!("{GPU_LABEL}#{generation} {rest}")
}

fn labelled_generation(message: &str) -> Option<u32> {
    let digits = |s: &str| -> Option<u32> {
        let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
        s[..end].parse().ok()
    };
    if let Some(at) = message.find(&format!("{GPU_LABEL}#")) {
        return digits(&message[at + GPU_LABEL.len() + 1..]);
    }
    let at = message.find(&format!("{GPU_LABEL}/"))?;
    digits(message[at + GPU_LABEL.len() + 1..].split('/').nth(1)?)
}

static GPU_FAILED: AtomicBool = AtomicBool::new(false);

static GPU_ERROR: Mutex<Option<String>> = Mutex::new(None);

static ERROR_RUN: Mutex<Option<(Instant, Instant)>> = Mutex::new(None);

const ERROR_RUN_GAP: Duration = Duration::from_millis(250);

const ERROR_RUN_MAX: Duration = Duration::from_secs(1);

fn errors_persist() -> bool {
    let now = Instant::now();
    let Ok(mut run) = ERROR_RUN.lock() else {
        return true;
    };
    let start = match *run {
        Some((start, last)) if now.duration_since(last) <= ERROR_RUN_GAP => start,
        _ => now,
    };
    *run = Some((start, now));
    now.duration_since(start) > ERROR_RUN_MAX
}

fn install_error_handler(device: &RenderDevice) {
    device
        .wgpu_device()
        .on_uncaptured_error(Arc::new(|error: wgpu::Error| {
            let message = error.to_string();
            if message.contains(GPU_LABEL)
                && let Some(generation) = labelled_generation(&message)
                && generation != CURRENT_GENERATION.load(Ordering::Acquire)
            {
                crate::log_warn!(
                    "shaders",
                    "a superseded shader pack's pipeline failed: {message}"
                );
                return;
            }
            if message.contains(GPU_LABEL) || GPU_FAILED.load(Ordering::Acquire) {
                GPU_FAILED.store(true, Ordering::Release);
                if let Ok(mut slot) = GPU_ERROR.lock() {
                    slot.get_or_insert(message);
                }
                return;
            }
            #[cfg(feature = "opengl")]
            if matches!(error, wgpu::Error::Validation { .. }) {
                crate::log_warn_once!(
                    "render",
                    "OpenGL: skipped what the driver refused: {message}"
                );
                return;
            }
            if matches!(error, wgpu::Error::Validation { .. }) {
                crate::log_warn_once!("render", "validation error: {message}");
                if !errors_persist() {
                    return;
                }
            }
            crate::log_error!("render", "Handling wgpu errors as fatal by default");
            panic!("wgpu error: {message}\n");
        }));
}

fn timing_requested() -> bool {
    crate::platform::env::flag("MC_SHADERPACK_TIMING")
}

const TIMED_STAGES: [&str; 11] = [
    "clears",
    "begin",
    "shadow",
    "prepare",
    "sky",
    "opaque",
    "entities",
    "deferred",
    "translucent",
    "composite",
    "final",
];

fn report_pack_timing(
    diagnostics: Res<bevy::diagnostic::DiagnosticsStore>,
    inputs: Option<Res<inputs::Inputs>>,
    mut last: Local<Option<std::time::Instant>>,
) {
    let now = std::time::Instant::now();
    if last.is_some_and(|at| now.duration_since(at) < std::time::Duration::from_secs(1)) {
        return;
    }
    *last = Some(now);
    let read = |stage: &str, field: &str| {
        let tail = format!("shaderpack/{stage}/{field}");
        diagnostics
            .iter()
            .find(|d| d.path().as_str().ends_with(&tail))
            .and_then(|d| d.smoothed())
    };
    let gpu = TIMED_STAGES
        .iter()
        .any(|stage| read(stage, "elapsed_gpu").is_some());
    let field = if gpu { "elapsed_gpu" } else { "elapsed_cpu" };
    let stages: Vec<(&str, f64)> = TIMED_STAGES
        .iter()
        .filter_map(|stage| Some((*stage, read(stage, field)?)))
        .collect();
    if stages.is_empty() {
        return;
    }
    let total: f64 = stages.iter().map(|(_, ms)| ms).sum();
    let line = stages
        .iter()
        .map(|(stage, ms)| format!("{stage} {ms:.2}"))
        .collect::<Vec<_>>()
        .join("  ");
    crate::log_info!(
        "shaders",
        "pack frame {} {total:.2} ms: {line}",
        if gpu {
            "gpu"
        } else {
            "cpu (no timestamp queries)"
        }
    );
    if let Some(inputs) = inputs {
        crate::log_info!(
            "shaders",
            "pack eye: isEyeInWater {}, eyeBrightness {:?}, fog {:?}",
            inputs.eye_in as i32,
            (inputs.eye_light * 16).to_array(),
            inputs.fog_color.to_array()
        );
    }
}

fn drop_failed_pack(render: Option<ResMut<frame::PackRender>>) {
    if !GPU_FAILED.load(Ordering::Acquire) {
        return;
    }
    let Some(mut render) = render else {
        return;
    };
    let generation = render.generation();
    if generation != 0 {
        render.reject_install();
        let message = GPU_ERROR
            .lock()
            .ok()
            .and_then(|mut e| e.take())
            .unwrap_or_default();
        crate::log_warn!(
            "shaders",
            "the GPU rejected the shader pack, drawing the built-in terrain: {message}"
        );
        if let Some(name) = crate::platform::storage::SHADER_PACK.load() {
            crate::shaderpack::FAILED.set(vec![name.trim().to_owned()]);
        }
    }
    GPU_FAILED.store(false, Ordering::Release);
}

pub(crate) const RAW_VIEWS: bool = !cfg!(gl_backend);

pub(crate) fn allow_display_view(image: &mut Image) {
    if RAW_VIEWS && image.texture_descriptor.format == TextureFormat::Rgba8UnormSrgb {
        image.texture_descriptor.view_formats = &[TextureFormat::Rgba8Unorm];
    }
}

pub(crate) struct ShaderPackPlugin;

impl Plugin for ShaderPackPlugin {
    fn build(&self, app: &mut App) {
        #[cfg(not(feature = "native_shaders"))]
        let pack_installed = resource_exists::<install::CompiledPack>;
        #[cfg(feature = "native_shaders")]
        let pack_installed =
            resource_exists::<install::CompiledPack>.or_else(resource_exists::<native::NativePack>);
        app.init_resource::<inputs::Inputs>().add_systems(
            Update,
            (
                (install::sync_compiled_pack, install::sync_pack_vertices).chain(),
                loading::loading_toast.after(crate::renderer::frame_view::FrameViewSystems),
                inputs::gather_inputs
                    .after(crate::renderer::frame_view::FrameViewSystems)
                    .after(crate::renderer::systems::update_lightmap)
                    .run_if(pack_installed),
            ),
        );
        #[cfg(feature = "native_shaders")]
        native::build(app);
        if timing_requested() {
            #[cfg(not(feature = "budget"))]
            app.add_plugins(bevy::render::diagnostic::RenderDiagnosticsPlugin);
            app.add_systems(Update, report_pack_timing);
        }
        app.add_plugins(bevy::render::extract_component::ExtractComponentPlugin::<
            crate::renderer::hand::HandCamera,
        >::default());
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        #[cfg(feature = "builtin_shaders")]
        render_app.add_systems(
            Render,
            frame::hide_world_shadows
                .in_set(RenderSystems::CreateViews)
                .after(bevy::pbr::prepare_lights),
        );
        render_app
            .add_systems(
                ExtractSchedule,
                (
                    frame::extract_pack,
                    entities::extract_entity_draws,
                    entities::extract_standard_draws,
                )
                    .chain(),
            )
            .add_systems(
                Render,
                (
                    (
                        drop_failed_pack,
                        pipelines::prepare_pipelines,
                        pipelines::prepare_blit,
                        frame::take_over_view,
                    )
                        .chain()
                        .in_set(RenderSystems::PrepareAssets),
                    frame::prepare_uniforms
                        .in_set(RenderSystems::PrepareResources)
                        .before(crate::renderer::terrain_pool::cull::prepare_cull),
                    plan::prepare_plan.in_set(RenderSystems::PrepareBindGroups),
                    #[cfg(feature = "animated_textures")]
                    packatlas::animate_pack_atlas
                        .in_set(RenderSystems::PrepareBindGroups)
                        .after(plan::prepare_plan),
                    entities::prepare_entity_draws
                        .in_set(RenderSystems::PrepareBindGroups)
                        .after(plan::prepare_plan),
                ),
            )
            .add_systems(
                Core3d,
                node::pack_frame
                    .after(Core3dSystems::MainPass)
                    .before(Core3dSystems::EarlyPostProcess),
            );
    }

    fn finish(&self, app: &mut App) {
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        install_error_handler(render_app.world().resource::<RenderDevice>());
        formats::init_formats(
            render_app
                .world()
                .resource::<bevy::render::renderer::RenderAdapter>(),
        );
        render_app.insert_resource(frame::PackRender::new());
        #[cfg(feature = "native_shaders")]
        native::finish(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_name_their_install() {
        assert_eq!(
            labelled_generation("In create_render_pipeline, label = 'shaderpack#12 composite'"),
            Some(12)
        );
        assert_eq!(
            labelled_generation("ShaderModule 'shaderpack/Solas V3/7/final.fsh.wgsl' invalid"),
            Some(7)
        );
        assert_eq!(
            labelled_generation("bind group 'shaderpack composite' invalid"),
            None
        );
    }
}
