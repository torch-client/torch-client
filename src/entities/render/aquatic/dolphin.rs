use azalea_registry::builtin::EntityKind;

use crate::entities::RenderSpec;
use crate::entities::models::aquatic::dolphin;
use crate::entities::registry::Registry;
use crate::entities::render::add_adult_and_baby;

pub fn register(registry: &mut Registry) {
    add_adult_and_baby(
        registry,
        &[EntityKind::Dolphin],
        RenderSpec::new(
            "dolphin",
            dolphin::dolphin_layer,
            |_| "entity/dolphin/dolphin".into(),
            dolphin::setup_anim,
        ),
        RenderSpec::new(
            "dolphin_baby",
            dolphin::baby_dolphin_layer,
            |_| "entity/dolphin/dolphin_baby".into(),
            dolphin::setup_anim,
        ),
    );
}
