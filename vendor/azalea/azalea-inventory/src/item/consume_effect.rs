use azalea_buf::AzBuf;
use azalea_core::{codec_utils::is_default, sound::CustomSound};
use azalea_registry::{
    Holder, HolderSet,
    builtin::{ConsumeEffectKind, MobEffect, SoundEvent},
    identifier::Identifier,
};
use serde::Serialize;

use crate::components::MobEffectInstance;

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum ConsumeEffect {
    ApplyEffects {
        #[serde(skip_serializing_if = "is_default")]
        effects: Vec<MobEffectInstance>,
        #[serde(skip_serializing_if = "is_default")]
        probability: f32,
    },
    RemoveEffects {
        #[serde(skip_serializing_if = "is_default")]
        effects: HolderSet<MobEffect, Identifier>,
    },
    ClearAllEffects,
    TeleportRandomly {
        #[serde(skip_serializing_if = "is_default")]
        diameter: f32,
        #[serde(skip_serializing_if = "is_true")]
        directional_particles: bool,
    },
    PlaySound {
        sound: Holder<SoundEvent, CustomSound>,
    },
}

fn is_true(value: &bool) -> bool {
    *value
}

impl From<ConsumeEffect> for ConsumeEffectKind {
    fn from(effect: ConsumeEffect) -> Self {
        match effect {
            ConsumeEffect::ApplyEffects { .. } => ConsumeEffectKind::ApplyEffects,
            ConsumeEffect::RemoveEffects { .. } => ConsumeEffectKind::RemoveEffects,
            ConsumeEffect::ClearAllEffects => ConsumeEffectKind::ClearAllEffects,
            ConsumeEffect::TeleportRandomly { .. } => ConsumeEffectKind::TeleportRandomly,
            ConsumeEffect::PlaySound { .. } => ConsumeEffectKind::PlaySound,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn test_read_write_teleport_randomly() {
        let contents = [3, 0x41, 0, 0, 0, 0];
        let mut buf = Cursor::new(contents.as_slice());
        let effect = ConsumeEffect::azalea_read(&mut buf).unwrap();
        assert_eq!(buf.position(), contents.len() as u64);
        assert_eq!(
            effect,
            ConsumeEffect::TeleportRandomly {
                diameter: 8.0,
                directional_particles: false,
            }
        );

        let mut out = Vec::new();
        effect.azalea_write(&mut out).unwrap();
        assert_eq!(out, contents);
    }
}
