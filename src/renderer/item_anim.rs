use std::sync::Arc;

use bevy::prelude::*;
use bevy::render::Extract;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    Extent3d, Origin3d, TexelCopyBufferLayout, TexelCopyTextureInfo, TextureAspect,
};
use bevy::render::renderer::RenderQueue;
use bevy::render::texture::GpuImage;

use super::atlas_anim::{AtlasClock, INTERPOLATES, blend_byte};
use super::item_assets::ItemAssets;
use crate::items::frames::ItemFrames;

#[derive(Resource, Default)]
pub struct ItemAnimator {
    ticks: u64,
    due: Vec<(AssetId<Image>, Arc<ItemFrames>)>,
    mixed: Vec<u8>,
    #[cfg(all(feature = "shader_support", gl_backend))]
    pub(crate) written: Vec<AssetId<Image>>,
}

pub fn extract_item_frames(
    clock: Res<AtlasClock>,
    items: Extract<Option<Res<ItemAssets>>>,
    mut animator: ResMut<ItemAnimator>,
) {
    if !clock.steps() {
        return;
    }
    animator.ticks = animator.ticks.wrapping_add(1);
    animator.due.clear();
    if let Some(items) = items.as_ref() {
        animator.due.extend(
            items
                .animated()
                .map(|(image, frames)| (image, frames.clone())),
        );
    }
}

pub fn upload_item_frames(
    images: Res<RenderAssets<GpuImage>>,
    queue: Res<RenderQueue>,
    mut animator: ResMut<ItemAnimator>,
) {
    let animator = &mut *animator;
    #[cfg(all(feature = "shader_support", gl_backend))]
    animator.written.clear();
    if animator.due.is_empty() {
        return;
    }
    crate::prof_span!("render:upload_item_frames");
    for (id, frames) in animator.due.drain(..) {
        let Some(gpu) = images.get(id) else { continue };
        let size = gpu.texture_descriptor.size;
        if (size.width, size.height) != frames.size {
            continue;
        }
        let mut shown = frames.shown.lock();
        for (sprite, shown) in frames.sprites.iter().zip(shown.iter_mut()) {
            let tex = &sprite.tex;
            let now = tex.at(animator.ticks, INTERPOLATES);
            if now == *shown {
                continue;
            }
            let pixels = if now.share == 0 {
                tex.pixels(now.frame)
            } else {
                let pair = tex.pixels(now.frame).iter().zip(tex.pixels(now.next));
                animator.mixed.clear();
                animator
                    .mixed
                    .extend(pair.map(|(&from, &to)| blend_byte(from, to, now.share)));
                &animator.mixed[..]
            };
            queue.write_texture(
                TexelCopyTextureInfo {
                    texture: &gpu.texture,
                    mip_level: 0,
                    origin: Origin3d {
                        x: sprite.x,
                        y: 0,
                        z: 0,
                    },
                    aspect: TextureAspect::All,
                },
                pixels,
                TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(tex.w * 4),
                    rows_per_image: Some(tex.h),
                },
                Extent3d {
                    width: tex.w,
                    height: tex.h,
                    depth_or_array_layers: 1,
                },
            );
            *shown = now;
            #[cfg(all(feature = "shader_support", gl_backend))]
            if animator.written.last() != Some(&id) {
                animator.written.push(id);
            }
        }
    }
}
