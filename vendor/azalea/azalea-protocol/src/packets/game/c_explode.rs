use azalea_buf::AzBuf;
use azalea_core::{position::Vec3, sound::CustomSound};
use azalea_entity::particle::Particle;
use azalea_protocol_macros::ClientboundGamePacket;
use azalea_registry::builtin::SoundEvent;

#[derive(AzBuf, ClientboundGamePacket, Clone, Debug, PartialEq)]
pub struct ClientboundExplode {
    pub center: Vec3,
    pub radius: f32,
    pub block_count: i32,
    pub player_knockback: Option<Vec3>,
    pub explosion_particle: Particle,
    pub explosion_sound: azalea_registry::Holder<SoundEvent, CustomSound>,
    pub block_particles: Vec<Weighted<ExplosionParticleInfo>>,
    pub play_sound: bool,
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use azalea_buf::AzBuf;

    use super::*;

    #[test]
    fn test_read_write_play_sound() {
        let contents = [
            0x3F, 0xF0, 0, 0, 0, 0, 0, 0,
            0x40, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 0, 0, 0,
            0x40, 0x80, 0, 0,
            0, 0, 0, 7,
            0, 0, 1, 0, 1,
        ];
        let mut buf = Cursor::new(contents.as_slice());
        let packet = ClientboundExplode::azalea_read(&mut buf).unwrap();
        assert_eq!(buf.position(), contents.len() as u64);
        assert_eq!(packet.block_count, 7);
        assert!(packet.play_sound);

        let mut out = Vec::new();
        packet.azalea_write(&mut out).unwrap();
        assert_eq!(out, contents);
    }
}

#[derive(AzBuf, Clone, Debug, PartialEq)]
pub struct Weighted<T: AzBuf> {
    pub value: T,
    #[var]
    pub weight: i32,
}

#[derive(AzBuf, Clone, Debug, PartialEq)]
pub struct ExplosionParticleInfo {
    pub particle: Particle,
    pub scaling: f32,
    pub speed: f32,
}
