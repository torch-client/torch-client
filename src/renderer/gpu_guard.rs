use std::sync::atomic::{AtomicU32, Ordering};

use bevy::asset::{AssetEvent, AssetEventSystems, AssetId};
use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use bevy::render::error_handler::{ErrorType, RenderError, RenderErrorHandler, RenderErrorPolicy};
use bevy::render::render_resource::{TextureDimension, TextureFormat, TextureUsages};
use bevy::render::renderer::RenderDevice;

static MAX_TEXTURE_SIDE: AtomicU32 = AtomicU32::new(0);

const UNKNOWN_DEVICE_SIDE: u32 = 8192;

pub(crate) fn max_texture_side() -> u32 {
    match MAX_TEXTURE_SIDE.load(Ordering::Relaxed) {
        0 => UNKNOWN_DEVICE_SIDE,
        side => side,
    }
}

const MAX_ERRORED_FRAMES: u32 = 10;

#[derive(Resource, Default)]
struct RenderErrorStreak {
    last_frame: u32,
    frames: u32,
}

fn on_render_error(
    error: &RenderError,
    main_world: &mut World,
    _render_world: &mut World,
) -> RenderErrorPolicy {
    let quit = |main_world: &mut World, why: &str| {
        crate::log_error!("render", "quitting: {why}");
        #[cfg(not(target_arch = "wasm32"))]
        crate::diag::panic_report::record_quit(why);
        main_world.write_message(AppExit::error());
        RenderErrorPolicy::StopRendering
    };
    if !matches!(error.ty, ErrorType::Validation) {
        return quit(
            main_world,
            &format!("{:?} render error: {}", error.ty, error.description),
        );
    }
    if cfg!(feature = "opengl") {
        crate::log_warn_once!(
            "render",
            "OpenGL: drawing on through a validation error: {}",
            error.description
        );
        return RenderErrorPolicy::Ignore;
    }
    let frame = main_world
        .get_resource::<bevy::diagnostic::FrameCount>()
        .map_or(0, |f| f.0);
    let mut streak = main_world.get_resource_or_insert_with(RenderErrorStreak::default);
    streak.frames = if frame.wrapping_sub(streak.last_frame) <= 1 {
        streak.frames + 1
    } else {
        1
    };
    streak.last_frame = frame;
    let frames = streak.frames;
    if frames > MAX_ERRORED_FRAMES {
        return quit(
            main_world,
            &format!("a validation error on {frames} frames in a row"),
        );
    }
    crate::log_warn!(
        "render",
        "validation error ignored ({frames} of {MAX_ERRORED_FRAMES} frames in a row before quitting)"
    );
    RenderErrorPolicy::Ignore
}

fn shrink(image: &mut Image, limit: u32) -> Result<(u32, u32), &'static str> {
    let descriptor = &image.texture_descriptor;
    let (width, height) = (descriptor.size.width, descriptor.size.height);
    if descriptor.dimension != TextureDimension::D2 || descriptor.size.depth_or_array_layers != 1 {
        return Err("it is not a single 2D layer");
    }
    if descriptor.mip_level_count != 1 {
        return Err("it has a mip chain");
    }
    if descriptor.usage.contains(TextureUsages::RENDER_ATTACHMENT) {
        return Err("it is a render target");
    }
    let channels = match descriptor.format {
        TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb => 4,
        TextureFormat::R8Unorm => 1,
        _ => return Err("its format is not 8-bit RGBA or R8"),
    };
    let Some(data) = image.data.take() else {
        return Err("its pixels are already on the GPU");
    };
    if data.len() != width as usize * height as usize * channels {
        image.data = Some(data);
        return Err("its data is not one tightly packed level");
    }
    let fit = limit as f32 / width.max(height) as f32;
    let new_width = ((width as f32 * fit) as u32).clamp(1, limit);
    let new_height = ((height as f32 * fit) as u32).clamp(1, limit);
    let filter = image::imageops::FilterType::Triangle;
    let resized = if channels == 4 {
        image::RgbaImage::from_raw(width, height, data).map(|source| {
            image::imageops::resize(&source, new_width, new_height, filter).into_raw()
        })
    } else {
        image::GrayImage::from_raw(width, height, data).map(|source| {
            image::imageops::resize(&source, new_width, new_height, filter).into_raw()
        })
    };
    let Some(resized) = resized else {
        return Err("its data is not one tightly packed level");
    };
    image.data = Some(resized);
    image.texture_descriptor.size.width = new_width;
    image.texture_descriptor.size.height = new_height;
    Ok((new_width, new_height))
}

fn fit_images_to_device(
    device: Option<Res<RenderDevice>>,
    mut events: MessageReader<AssetEvent<Image>>,
    mut images: ResMut<Assets<Image>>,
    gui_atlas: Option<Res<crate::gui::atlas_writes::AtlasWrites>>,
    mut swept: Local<bool>,
    mut reported: Local<HashSet<AssetId<Image>>>,
) {
    let Some(device) = device else { return };
    let limit = device.limits().max_texture_dimension_2d;
    MAX_TEXTURE_SIDE.store(limit, Ordering::Relaxed);

    let ids: Vec<AssetId<Image>> = if *swept {
        events
            .read()
            .filter_map(|event| match event {
                AssetEvent::Added { id } | AssetEvent::Modified { id } => Some(*id),
                _ => None,
            })
            .collect()
    } else {
        *swept = true;
        events.clear();
        images.ids().collect()
    };

    let gui_atlas = gui_atlas.and_then(|writes| writes.image.as_ref().map(Handle::id));
    for id in ids {
        let Some(image) = images.get(id) else {
            continue;
        };
        let size = image.texture_descriptor.size;
        if size.width.max(size.height) <= limit {
            continue;
        }
        let outcome = if gui_atlas == Some(id) {
            Err("it is the GUI atlas, which is written into by pixel position")
        } else {
            match images.get_mut_untracked(id) {
                Some(image) => shrink(image, limit),
                None => continue,
            }
        };
        match outcome {
            Ok((width, height)) => crate::log_warn!(
                "render",
                "texture {}×{} is over this GPU's {limit} px limit; scaled down to {width}×{height}",
                size.width,
                size.height
            ),
            Err(why) if reported.insert(id) => crate::log_error!(
                "render",
                "texture {}×{} is over this GPU's {limit} px limit and cannot be scaled down: {why}",
                size.width,
                size.height
            ),
            Err(_) => {}
        }
    }
}

#[cfg(target_os = "android")]
fn disable_occlusion_culling(
    mut support: ResMut<bevy::render::batching::gpu_preprocessing::GpuPreprocessingSupport>,
) {
    use bevy::render::batching::gpu_preprocessing::GpuPreprocessingMode;
    support.max_supported_mode = support.min(GpuPreprocessingMode::PreprocessingOnly);
}

pub struct GpuGuardPlugin;

impl Plugin for GpuGuardPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(RenderErrorHandler(on_render_error))
            .add_systems(PostUpdate, fit_images_to_device.after(AssetEventSystems));
        #[cfg(target_os = "android")]
        if let Some(render_app) = app.get_sub_app_mut(bevy::render::RenderApp) {
            use bevy::render::batching::gpu_preprocessing::GpuPreprocessingSupport;
            render_app.add_systems(
                bevy::render::RenderStartup,
                disable_occlusion_culling
                    .after(bevy::render::init_gpu_resource::<GpuPreprocessingSupport>),
            );
        }
    }
}
