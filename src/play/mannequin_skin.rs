use azalea_inventory::components::{PlayerModelType, PlayerSkinPatch, Profile, ResourceTexture};

use crate::entities::patch_texture;
use crate::entities::state::AvatarSkin;

#[cfg(feature = "skins")]
pub(super) use crate::client::skins::generation;
#[cfg(feature = "skins")]
use crate::client::skins::mannequin_skin as own_skin;

#[cfg(not(feature = "skins"))]
pub(super) fn generation() -> u32 {
    0
}

#[cfg(not(feature = "skins"))]
fn own_skin(profile: &Profile) -> Option<AvatarSkin> {
    use azalea_inventory::components::PartialOrFullProfile as P;
    let id = match &*profile.unpack {
        P::Full(full) => full.uuid.as_u128(),
        P::Partial(partial) => partial.id.map_or(0, |id| id.as_u128()),
    };
    Some(AvatarSkin::shipped(crate::client::tablist::default_skin(
        id,
    )))
}

pub(super) fn resolve(
    profile: &Profile,
    previous: Option<AvatarSkin>,
) -> (AvatarSkin, Option<u32>) {
    let seen = generation();
    match own_skin(profile) {
        Some(own) => (patched(own, &profile.skin_patch), None),
        None => (previous.unwrap_or(AvatarSkin::DEFAULT), Some(seen)),
    }
}

fn patched(own: AvatarSkin, patch: &PlayerSkinPatch) -> AvatarSkin {
    let name =
        |texture: &Option<ResourceTexture>| texture.as_ref().and_then(|t| patch_texture(&t.id));
    let body = name(&patch.body);
    let model = patch
        .model
        .filter(|_| body.is_some() || patch.body.is_none());
    AvatarSkin {
        body: body.unwrap_or(own.body),
        cape: name(&patch.cape).or(own.cape),
        elytra: name(&patch.elytra).or(own.elytra),
        slim: model.map_or(own.slim, |model| model == PlayerModelType::Slim),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texture(id: &str) -> Option<ResourceTexture> {
        Some(ResourceTexture {
            id: azalea_registry::identifier::Identifier::new(id),
        })
    }

    #[test]
    fn a_patch_replaces_only_what_it_names() {
        let own = AvatarSkin {
            body: "skin/a",
            cape: Some("skin/b"),
            elytra: None,
            slim: true,
        };
        assert_eq!(patched(own, &PlayerSkinPatch::default()), own);

        let patch = PlayerSkinPatch {
            body: texture("minecraft:entity/player/wide/kai"),
            model: Some(PlayerModelType::Wide),
            ..Default::default()
        };
        let worn = patched(own, &patch);
        assert_eq!(
            worn,
            AvatarSkin {
                body: "entity/player/wide/kai",
                slim: false,
                ..own
            }
        );

        let patch = PlayerSkinPatch {
            cape: texture("carsim:cape/pilot"),
            ..Default::default()
        };
        assert_eq!(
            patched(own, &patch),
            AvatarSkin {
                cape: Some("carsim:cape/pilot"),
                ..own
            }
        );
    }

    #[test]
    fn a_refused_body_changes_nothing() {
        let own = AvatarSkin {
            body: "skin/a",
            cape: None,
            elytra: None,
            slim: true,
        };
        for id in ["minecraft:Not A Path", "minecraft:../../icon", "Bad:kai"] {
            let patch = PlayerSkinPatch {
                body: texture(id),
                model: Some(PlayerModelType::Wide),
                ..Default::default()
            };
            assert_eq!(patched(own, &patch), own, "{id}");
        }
    }

    #[test]
    fn an_empty_profile_wears_the_default_skin() {
        let (skin, waiting) = resolve(&Profile::default(), None);
        assert_eq!(skin, AvatarSkin::DEFAULT);
        assert_eq!(skin.body, "entity/player/slim/alex");
        assert!(skin.slim);
        assert_eq!(waiting, None);
    }
}
