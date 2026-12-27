use azalea_registry::builtin::EntityKind;

use crate::entities::models::aquatic::allay;
use crate::entities::registry::Registry;
use crate::entities::{Blend, RenderSpec};

pub fn register(registry: &mut Registry) {
    registry.add(
        EntityKind::Allay,
        RenderSpec::new(
            "allay",
            allay::layer,
            |_| "entity/allay/allay".into(),
            allay::setup_anim,
        )
        .with_blend(Blend::Translucent),
    );
}
