use std::sync::atomic::{AtomicU32, Ordering};

use bevy::prelude::*;

use super::install::CompiledPack;
#[cfg(feature = "native_shaders")]
use super::native::NativePack;
use crate::gui::toast::{SystemId, ToastEvent};
use crate::text::Style;

const QUIET: f64 = 2.0;

static DRAWN: AtomicU32 = AtomicU32::new(0);

pub(super) fn note_drawn(generation: u32) {
    if generation != 0 {
        DRAWN.store(generation, Ordering::Release);
    }
}

#[derive(Default)]
pub(super) struct Watch {
    key: Option<(String, u64)>,
    since: f64,
    failed_sets: u64,
    raised: Option<f64>,
    done: bool,
}

pub(super) fn loading_toast(
    gui: Res<crate::gui::GuiState>,
    view: Res<crate::renderer::FrameView>,
    time: Res<Time<Real>>,
    glsl: Option<Res<CompiledPack>>,
    #[cfg(feature = "native_shaders")] native: Option<Res<NativePack>>,
    mut watch: Local<Watch>,
) {
    let now = time.elapsed_secs_f64();
    let revision = gui.shaderpacks.revision();
    let selected = gui.shaderpacks.loaded.as_ref().map(|l| l.name.as_str());
    if watch.key.as_ref().map(|(name, rev)| (name.as_str(), *rev))
        != selected.map(|name| (name, revision))
    {
        *watch = Watch {
            key: selected.map(|name| (name.to_owned(), revision)),
            since: now,
            failed_sets: crate::shaderpack::FAILED.sets(),
            raised: None,
            done: selected.is_none(),
        };
    }
    if watch.done {
        return;
    }
    let Some((name, revision)) = watch.key.clone() else {
        return;
    };

    let installed = glsl
        .as_deref()
        .and_then(|pack| pack.generation_for(&name, revision));
    #[cfg(feature = "native_shaders")]
    let installed = installed.or_else(|| {
        native
            .as_deref()
            .and_then(|pack| pack.generation_for(&name, revision))
    });
    if installed.is_some_and(|generation| generation == DRAWN.load(Ordering::Acquire)) {
        if watch.raised.is_some() {
            raise(&crate::lang::trf!("shaderpacks.toast.loaded", name));
        }
        watch.done = true;
        return;
    }
    if crate::shaderpack::FAILED.sets() != watch.failed_sets
        && crate::shaderpack::FAILED.get().contains(&name)
    {
        raise(&crate::lang::trf!("shaderpacks.toast.failed", name));
        watch.done = true;
        return;
    }

    if !view.in_world || gui.screen == crate::gui::Screen::ShaderOptions {
        watch.since = now;
        return;
    }
    if now - watch.since < QUIET {
        return;
    }
    let every = (gui.options.toast_time as f64 / 20.0).max(0.25);
    if watch.raised.is_none_or(|at| now - at >= every) {
        raise(&crate::lang::trf!("shaderpacks.toast.loading", name));
        watch.raised = Some(now);
    }
}

fn raise(message: &str) {
    let Some(shared) = crate::SHARED.get() else {
        return;
    };
    crate::session::queue_toasts(
        shared,
        [ToastEvent::System {
            id: SystemId::ShaderPackLoad,
            title: crate::text::styled(
                crate::lang::tr!("shaderpacks.toast.title"),
                Style::default(),
            ),
            message: crate::text::styled(message, Style::default()),
            multiline: false,
        }],
    );
}
