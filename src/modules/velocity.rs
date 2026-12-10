use azalea::movement::KnockbackData;

use super::registry::{Id, velocity as setting};
use super::store;

pub fn keeps(data: &KnockbackData) -> bool {
    let s = store();
    if !s.enabled(Id::Velocity) {
        return true;
    }
    if matches!(data, KnockbackData::Add(_)) && super::auto_wind_charge::launching() {
        return true;
    }
    !s.flag(match data {
        KnockbackData::Set(_) => setting::KNOCKBACK,
        KnockbackData::Add(_) => setting::EXPLOSIONS,
    })
}

pub fn no_web() -> bool {
    let s = store();
    s.enabled(Id::Velocity) && s.flag(setting::NO_WEB)
}

pub fn no_water_drag() -> bool {
    let s = store();
    s.enabled(Id::Velocity) && s.flag(setting::NO_WATER_DRAG)
}
