use azalea_registry::builtin::EntityKind;

use crate::entities::geom::{BakedModel, LayerDef, PartState};
use crate::entities::models::humanoid::{villager, zombie};
use crate::entities::registry::Registry;
use crate::entities::state::EntityState;
use crate::entities::{RenderSpec, TexturePath};
use crate::items::model::path_or;

use super::armor;
use crate::entities::render::{add_adult_and_baby, aged_texture};

pub fn register(registry: &mut Registry) {
    add_adult_and_baby(
        registry,
        &[EntityKind::Villager],
        RenderSpec::new(
            "villager",
            villager::villager_layer,
            villager_texture,
            villager::setup_anim,
        ),
        RenderSpec::new(
            "villager_baby",
            villager::baby_villager_layer,
            villager_texture,
            villager::setup_anim,
        ),
    );
    register_profession_layers::<false>(
        registry,
        EntityKind::Villager,
        ProfessionLayers {
            adult: villager::villager_layer,
            adult_no_hat: villager::villager_no_hat_layer,
            baby: villager::baby_villager_layer,
            baby_no_hat: villager::baby_villager_no_hat_layer,
            setup: villager::setup_anim,
            names: [
                "villager_type",
                "villager_type_no_hat",
                "villager_baby_type",
                "villager_baby_type_no_hat",
                "villager_profession",
                "villager_profession_level",
            ],
        },
    );

    registry.add(
        EntityKind::WanderingTrader,
        RenderSpec::new(
            "wandering_trader",
            villager::villager_layer,
            |_| "entity/wandering_trader/wandering_trader".into(),
            villager::setup_anim,
        ),
    );

    registry.add(
        EntityKind::Witch,
        RenderSpec::new(
            "witch",
            villager::witch_layer,
            |_| "entity/witch/witch".into(),
            villager::witch_setup_anim,
        ),
    );

    add_adult_and_baby(
        registry,
        &[EntityKind::ZombieVillager],
        RenderSpec::new(
            "zombie_villager",
            zombie::zombie_villager_layer,
            zombie_villager_texture,
            zombie::setup_anim,
        ),
        RenderSpec::new(
            "zombie_villager_baby",
            zombie::baby_zombie_villager_layer,
            zombie_villager_texture,
            zombie::setup_anim,
        ),
    );
    armor::register_set(
        registry,
        &[EntityKind::ZombieVillager],
        [
            "zombie_villager_helmet",
            "zombie_villager_chestplate",
            "zombie_villager_leggings",
            "zombie_villager_boots",
        ],
        armor::ZOMBIE_VILLAGER,
        zombie::setup_anim,
        armor::ADULT,
    );
    register_profession_layers::<true>(
        registry,
        EntityKind::ZombieVillager,
        ProfessionLayers {
            adult: zombie::zombie_villager_layer,
            adult_no_hat: zombie::zombie_villager_no_hat_layer,
            baby: zombie::baby_zombie_villager_layer,
            baby_no_hat: zombie::baby_zombie_villager_no_hat_layer,
            setup: zombie::setup_anim,
            names: [
                "zombie_villager_type",
                "zombie_villager_type_no_hat",
                "zombie_villager_baby_type",
                "zombie_villager_baby_type_no_hat",
                "zombie_villager_profession",
                "zombie_villager_profession_level",
            ],
        },
    );
}

fn villager_texture(st: &EntityState) -> TexturePath {
    aged_texture(
        st,
        "entity/villager/villager",
        "entity/villager/villager_baby",
    )
}

fn zombie_villager_texture(st: &EntityState) -> TexturePath {
    aged_texture(
        st,
        "entity/zombie_villager/zombie_villager",
        "entity/zombie_villager/zombie_villager_baby",
    )
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hat {
    None,
    Partial,
    Full,
}

const FULL_HAT_TYPES: [&str; 2] = ["desert", "snow"];

const FULL_HAT_PROFESSIONS: [&str; 5] =
    ["farmer", "fisherman", "fletcher", "librarian", "shepherd"];

const PARTIAL_HAT_PROFESSIONS: [&str; 1] = ["butcher"];

const LEVEL_LOCATIONS: [&str; 5] = ["stone", "iron", "gold", "emerald", "diamond"];

fn villager_type(st: &EntityState) -> &str {
    path_or(st.extras.villager_kind, "plains")
}

fn profession(st: &EntityState) -> &str {
    path_or(st.extras.villager_profession, "none")
}

fn type_hat(st: &EntityState, zombie_villager: bool) -> Hat {
    if zombie_villager {
        Hat::None
    } else if FULL_HAT_TYPES.contains(&villager_type(st)) {
        Hat::Full
    } else {
        Hat::None
    }
}

fn profession_hat(st: &EntityState) -> Hat {
    let p = profession(st);
    if FULL_HAT_PROFESSIONS.contains(&p) {
        Hat::Full
    } else if PARTIAL_HAT_PROFESSIONS.contains(&p) {
        Hat::Partial
    } else {
        Hat::None
    }
}

fn type_hat_visible(st: &EntityState, zombie_villager: bool) -> bool {
    let profession = profession_hat(st);
    profession == Hat::None
        || (profession == Hat::Partial && type_hat(st, zombie_villager) != Hat::Full)
}

struct ProfessionLayers {
    adult: fn() -> LayerDef,
    adult_no_hat: fn() -> LayerDef,
    baby: fn() -> LayerDef,
    baby_no_hat: fn() -> LayerDef,
    setup: fn(&BakedModel, &mut [PartState], &EntityState),
    names: [&'static str; 6],
}

fn register_profession_layers<const ZOMBIE: bool>(
    registry: &mut Registry,
    kind: EntityKind,
    l: ProfessionLayers,
) {
    let textures: [fn(&EntityState) -> TexturePath; 4] = [
        type_texture::<ZOMBIE>,
        baby_type_texture::<ZOMBIE>,
        profession_texture::<ZOMBIE>,
        level_texture::<ZOMBIE>,
    ];
    let visible: [fn(&EntityState) -> bool; 6] = [
        adult_hatted::<ZOMBIE>,
        adult_hatless::<ZOMBIE>,
        baby_hatted::<ZOMBIE>,
        baby_hatless::<ZOMBIE>,
        has_profession,
        has_level,
    ];
    let specs: [(
        &'static str,
        fn() -> LayerDef,
        fn(&EntityState) -> TexturePath,
        i32,
    ); 6] = [
        (l.names[0], l.adult, textures[0], 1),
        (l.names[1], l.adult_no_hat, textures[0], 1),
        (l.names[2], l.baby, textures[1], 1),
        (l.names[3], l.baby_no_hat, textures[1], 1),
        (l.names[4], l.adult, textures[2], 2),
        (l.names[5], l.adult, textures[3], 3),
    ];
    for (i, (name, layer, texture, depth_bias)) in specs.into_iter().enumerate() {
        registry.add(
            kind,
            RenderSpec::new(name, layer, texture, l.setup)
                .with_visible(visible[i])
                .with_depth_bias(depth_bias),
        );
    }
}

fn folder(zombie_villager: bool) -> &'static str {
    if zombie_villager {
        "zombie_villager"
    } else {
        "villager"
    }
}

fn type_texture<const ZOMBIE: bool>(st: &EntityState) -> TexturePath {
    format!("entity/{}/type/{}", folder(ZOMBIE), villager_type(st)).into()
}

fn baby_type_texture<const ZOMBIE: bool>(st: &EntityState) -> TexturePath {
    format!("entity/{}/baby/{}", folder(ZOMBIE), villager_type(st)).into()
}

fn profession_texture<const ZOMBIE: bool>(st: &EntityState) -> TexturePath {
    format!(
        "entity/{}/profession/{}",
        folder(ZOMBIE),
        profession_or_farmer(st)
    )
    .into()
}

fn level_texture<const ZOMBIE: bool>(st: &EntityState) -> TexturePath {
    format!("entity/{}/profession_level/{}", folder(ZOMBIE), level(st)).into()
}

fn profession_or_farmer(st: &EntityState) -> &str {
    match profession(st) {
        "none" => "farmer",
        other => other,
    }
}

fn level(st: &EntityState) -> &'static str {
    let level = st
        .extras
        .villager_level
        .clamp(1, LEVEL_LOCATIONS.len() as u32);
    LEVEL_LOCATIONS[level as usize - 1]
}

fn adult_hatted<const ZOMBIE: bool>(st: &EntityState) -> bool {
    !st.extras.is_baby && type_hat_visible(st, ZOMBIE)
}
fn adult_hatless<const ZOMBIE: bool>(st: &EntityState) -> bool {
    !st.extras.is_baby && !type_hat_visible(st, ZOMBIE)
}
fn baby_hatted<const ZOMBIE: bool>(st: &EntityState) -> bool {
    st.extras.is_baby && type_hat_visible(st, ZOMBIE)
}
fn baby_hatless<const ZOMBIE: bool>(st: &EntityState) -> bool {
    st.extras.is_baby && !type_hat_visible(st, ZOMBIE)
}
fn has_profession(st: &EntityState) -> bool {
    !st.extras.is_baby && profession(st) != "none"
}
fn has_level(st: &EntityState) -> bool {
    has_profession(st) && profession(st) != "nitwit"
}
