pub fn custom_layers(_app: &mut bevy::app::App) -> Option<bevy::log::BoxedLayer> {
    #[cfg(feature = "profiling")]
    return crate::diag::profiling::bridge_layer();
    #[cfg(not(feature = "profiling"))]
    None
}

pub fn fmt_layer(_app: &mut bevy::app::App) -> Option<bevy::log::BoxedFmtLayer> {
    #[cfg(target_os = "android")]
    return Some(Box::new(android::FileLayer));
    #[cfg(not(target_os = "android"))]
    None
}

#[cfg(target_os = "android")]
mod android {
    use bevy::log::tracing::{Event, Level, Subscriber, field::Field};
    use bevy::log::tracing_subscriber::{Layer, field::Visit, layer::Context};
    use std::fmt::Write as _;

    pub(super) struct FileLayer;

    const INFO_TARGETS: &[&str] = &[
        "bevy_render::renderer",
        "bevy_render::batching::gpu_preprocessing",
        "bevy_render::view::window",
    ];

    const DROPPED_TARGETS: &[&str] = &["bevy_ecs::schedule::schedule"];

    impl<S: Subscriber> Layer<S> for FileLayer {
        fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
            let meta = event.metadata();
            if DROPPED_TARGETS.contains(&meta.target())
                || (*meta.level() == Level::INFO && !INFO_TARGETS.contains(&meta.target()))
            {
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
            crate::platform::logcat::to_file(&text);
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
