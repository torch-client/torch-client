pub fn custom_layers(_app: &mut bevy::app::App) -> Option<bevy::log::BoxedLayer> {
    #[allow(unused_mut)]
    let mut layers: Vec<bevy::log::BoxedLayer> = Vec::new();
    #[cfg(not(target_os = "android"))]
    layers.push(Box::new(capture::CaptureLayer));
    #[cfg(feature = "profiling")]
    layers.extend(crate::diag::profiling::bridge_layer());
    match layers.len() {
        0 => None,
        1 => layers.pop(),
        _ => Some(Box::new(layers)),
    }
}

pub fn fmt_layer(_app: &mut bevy::app::App) -> Option<bevy::log::BoxedFmtLayer> {
    #[cfg(target_os = "android")]
    return Some(Box::new(capture::CaptureLayer));
    #[cfg(not(target_os = "android"))]
    None
}

mod capture {
    use bevy::log::tracing::{Event, Level, Subscriber, field::Field};
    use bevy::log::tracing_subscriber::{Layer, field::Visit, layer::Context};
    use std::fmt::Write as _;

    pub(super) struct CaptureLayer;

    const INFO_TARGETS: &[&str] = &[
        "bevy_render::renderer",
        "bevy_render::batching::gpu_preprocessing",
        "bevy_render::view::window",
    ];

    const DROPPED_TARGETS: &[&str] = &["bevy_ecs::schedule::schedule"];

    impl<S: Subscriber> Layer<S> for CaptureLayer {
        fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
            let meta = event.metadata();
            if DROPPED_TARGETS.contains(&meta.target()) {
                return;
            }
            let chatter = *meta.level() == Level::INFO && !INFO_TARGETS.contains(&meta.target());
            #[cfg(not(target_arch = "wasm32"))]
            let skip = chatter && !crate::diag::session_log::everything();
            #[cfg(target_arch = "wasm32")]
            let skip = chatter;
            if skip {
                return;
            }
            let level = match *meta.level() {
                Level::ERROR => "error",
                Level::WARN => "warn ",
                Level::INFO => "info ",
                _ => "debug",
            };
            let mut text = format!("{level} {} ", meta.target());
            event.record(&mut Fields(&mut text));
            #[cfg(not(target_arch = "wasm32"))]
            crate::diag::session_log::line(&text);
            if chatter {
                return;
            }
            #[cfg(target_os = "android")]
            crate::platform::logcat::to_file(&text);
            #[cfg(not(target_os = "android"))]
            crate::diag::export::push(&text);
        }
    }

    struct Fields<'a>(&'a mut String);

    impl Visit for Fields<'_> {
        fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
            let name = field.name();
            if name.starts_with("log.") {
                return;
            }
            if !self.0.ends_with(' ') {
                self.0.push(' ');
            }
            if name == "message" {
                let _ = write!(self.0, "{value:?}");
            } else {
                let _ = write!(self.0, "{name}={value:?}");
            }
        }
    }
}
