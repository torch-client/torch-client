use azalea_registry::builtin::EntityKind;

use crate::entities::RenderSpec;
use crate::entities::models::monsters::blaze;
use crate::entities::registry::Registry;

pub fn register(registry: &mut Registry) {
    registry.add(
        EntityKind::Blaze,
        RenderSpec::new(
            "blaze",
            blaze::layer,
            |_| "entity/blaze/blaze".into(),
            blaze::setup_anim,
        ),
    );
}
