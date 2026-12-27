use azalea_registry::builtin::EntityKind;

use crate::entities::TexturePath;
use crate::entities::models::humanoid::{illager, vex};
use crate::entities::registry::Registry;
use crate::entities::state::EntityState;
use crate::entities::{Blend, RenderSpec};

pub fn register(registry: &mut Registry) {
    registry.add(
        EntityKind::Evoker,
        RenderSpec::new(
            "evoker",
            illager::illager_layer,
            |_| "entity/illager/evoker".into(),
            illager::evoker_setup_anim,
        ),
    );
    registry.add(
        EntityKind::Illusioner,
        RenderSpec::new(
            "illusioner",
            illager::illager_layer,
            |_| "entity/illager/illusioner".into(),
            illager::illusioner_setup_anim,
        ),
    );
    registry.add(
        EntityKind::Pillager,
        RenderSpec::new(
            "pillager",
            illager::illager_layer,
            |_| "entity/illager/pillager".into(),
            illager::pillager_setup_anim,
        ),
    );
    registry.add(
        EntityKind::Vindicator,
        RenderSpec::new(
            "vindicator",
            illager::illager_layer,
            |_| "entity/illager/vindicator".into(),
            illager::vindicator_setup_anim,
        ),
    );
    registry.add(
        EntityKind::Vex,
        RenderSpec::new("vex", vex::vex_layer, vex_texture, vex::setup_anim)
            .with_blend(Blend::Translucent),
    );
}

fn vex_texture(st: &EntityState) -> TexturePath {
    if st.extras.charging {
        "entity/illager/vex_charging".into()
    } else {
        "entity/illager/vex".into()
    }
}
