use super::*;

pub(super) fn limit_framerate(
    gui: Res<crate::gui::GuiState>,
    view: Res<FrameView>,
    tracker: Res<crate::renderer::framerate::FramerateLimitTracker>,
    mut next_frame: Local<Option<Instant>>,
) {
    if cfg!(target_arch = "wasm32") {
        return;
    }
    let target = tracker.limit(&gui, view.in_world);
    let now = Instant::now();
    if target >= crate::gui::MAX_FPS_UNLIMITED {
        *next_frame = None;
        return;
    }
    let period = Duration::from_secs_f64(1.0 / target as f64);
    match next_frame.map(|deadline| deadline.min(now + period)) {
        Some(deadline) if deadline > now => {
            std::thread::sleep(deadline - now);
            *next_frame = Some(deadline + period);
        }
        Some(deadline) => {
            *next_frame = Some((deadline + period).max(now));
        }
        None => *next_frame = Some(now + period),
    }
}

#[derive(Resource)]
pub struct FrameGate {
    pub render: bool,
}

impl Default for FrameGate {
    fn default() -> Self {
        FrameGate { render: true }
    }
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(super) fn frame_gate_decision(
    now: Instant,
    deadline: Option<Instant>,
    period: Duration,
) -> (bool, Option<Instant>) {
    let tolerance = period / 4;
    match deadline {
        Some(deadline) if now + tolerance < deadline => (false, Some(deadline)),
        Some(deadline) => (true, Some((deadline + period).max(now))),
        None => (true, Some(now + period)),
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) fn web_frame_gate(
    gui: Res<crate::gui::GuiState>,
    mut gate: ResMut<FrameGate>,
    mut next_frame: Local<Option<Instant>>,
) {
    let target = gui.options.max_fps;
    if target >= crate::gui::MAX_FPS_UNLIMITED || gui.benchmark_running() {
        *next_frame = None;
        gate.render = true;
        return;
    }
    let period = Duration::from_secs_f64(1.0 / target as f64);
    let (render, next) = frame_gate_decision(Instant::now(), *next_frame, period);
    *next_frame = next;
    gate.render = render;
}

pub(super) fn unfocused_update_mode() -> bevy::winit::UpdateMode {
    bevy::winit::UpdateMode::reactive_low_power(std::time::Duration::from_secs_f64(1. / 30.))
}

#[cfg(target_arch = "wasm32")]
pub(super) fn web_visibility_pacing(
    mut settings: ResMut<bevy::winit::WinitSettings>,
    mut overridden: Local<bool>,
) {
    let held = web_sys::window()
        .and_then(|w| w.document())
        .is_some_and(|d| !d.hidden());
    if held == *overridden {
        return;
    }
    *overridden = held;
    settings.unfocused_mode = if held {
        settings.focused_mode
    } else {
        unfocused_update_mode()
    };
}

#[cfg(target_arch = "wasm32")]
#[derive(Resource, Default)]
pub(super) struct GatedCameras(pub(super) Vec<Entity>);

#[cfg(target_arch = "wasm32")]
pub(super) fn ungate_cameras(mut gated: ResMut<GatedCameras>, mut cameras: Query<&mut Camera>) {
    for entity in gated.0.drain(..) {
        if let Ok(mut camera) = cameras.get_mut(entity)
            && !camera.is_active
        {
            camera.is_active = true;
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) fn gate_cameras(
    gate: Res<FrameGate>,
    mut gated: ResMut<GatedCameras>,
    mut cameras: Query<(Entity, &mut Camera)>,
) {
    if gate.render {
        return;
    }
    for (entity, mut camera) in &mut cameras {
        if camera.is_active {
            camera.is_active = false;
            gated.0.push(entity);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn sync_vsync(
    state: Res<crate::gui::GuiState>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mut last: Local<Option<bool>>,
) {
    let wanted = state.options.vsync && !state.benchmark_running();
    if *last == Some(wanted) {
        return;
    }
    *last = Some(wanted);
    if let Ok(mut window) = windows.single_mut() {
        window.present_mode = present_override().unwrap_or(if wanted {
            bevy::window::PresentMode::AutoVsync
        } else {
            bevy::window::PresentMode::AutoNoVsync
        });
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn present_override() -> Option<bevy::window::PresentMode> {
    use bevy::window::PresentMode;
    let mode = match std::env::var("MC_PRESENT").ok()?.as_str() {
        "immediate" => PresentMode::Immediate,
        "mailbox" => PresentMode::Mailbox,
        "fifo" => PresentMode::Fifo,
        "fifo_relaxed" => PresentMode::FifoRelaxed,
        other => {
            crate::log_info!(
                "render",
                "MC_PRESENT={other} is not a present mode; ignored"
            );
            return None;
        }
    };
    crate::log_info!("render", "present mode forced to {mode:?} by MC_PRESENT");
    Some(mode)
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
pub(super) const DESKTOP_FRAME_LATENCY: std::num::NonZeroU32 =
    std::num::NonZeroU32::new(3).unwrap();

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
pub(super) fn frame_latency_override() -> Option<std::num::NonZeroU32> {
    let latency = std::env::var("MC_FRAME_LATENCY").ok()?.parse().ok()?;
    crate::log_info!(
        "render",
        "frame latency set to {latency} by MC_FRAME_LATENCY"
    );
    Some(latency)
}
