use azalea_registry::builtin::EntityKind;

use crate::entities::RenderSpec;
use crate::entities::models::aquatic::bat;
use crate::entities::registry::Registry;

pub fn register(registry: &mut Registry) {
    registry.add(
        EntityKind::Bat,
        RenderSpec::new(
            "bat",
            bat::layer,
            |_| "entity/bat/bat".into(),
            bat::setup_anim,
        ),
    );
}
