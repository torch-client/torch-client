use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use azalea::Client;
use azalea::entity::inventory::Inventory;
use azalea::entity::metadata::FallFlying;
use azalea_inventory::ItemStackData;
use azalea_registry::builtin::ItemKind;

use crate::modules::hands::{self, Owner};
use crate::modules::hotbar::{Restore, held_or_first};
use crate::modules::registry::options;
use crate::modules::roll_range;
use crate::modules::sent::{Look, sent_view, view_vector};
use crate::modules::turn::{self, Shape, SilentTurn};
use crate::play::interaction::{is_using_item, module_use_item};
use crate::session::{CameraAim, Gamemode, InteractionHand, SharedMutex};
use crate::util::mth::wrap_degrees;

options! {
    pub enum ThrowRotate {
        Legit = "Legit",
        Silent = "Silent",
        Snap = "Snap",
    }
}

const CAMERA_PITCH: f32 = 86.0;
const NEAR: f32 = 8.0;
const FAR: f64 = 256.0;
const BACK_TICKS: i64 = 20;
const BACK_NEAR: f32 = 2.0;

pub(in crate::modules) struct Aimer {
    silent: SilentTurn,
    turn: f32,
    back: Option<(Look, i64)>,
}

impl Aimer {
    pub const IDLE: Aimer = Aimer {
        silent: SilentTurn::IDLE,
        turn: 0.0,
        back: None,
    };

    pub fn start(&mut self, turn: (f32, f32)) {
        self.turn = roll_range(turn);
        self.back = None;
    }

    pub fn turn_back(&mut self, look: Look, now: i64) {
        self.back = Some((look, now + BACK_TICKS));
    }

    pub fn let_go(&mut self) {
        self.silent.drop_out();
    }

    pub fn settled(&self) -> bool {
        self.back.is_none()
    }

    pub fn steer(
        &mut self,
        bot: &Client,
        camera: Look,
        flags: u8,
        rotate: ThrowRotate,
        pitch: Option<f32>,
    ) -> Option<(f32, f32, u8)> {
        self.steer_to(
            bot,
            camera,
            flags,
            rotate,
            pitch.map(|pitch| Look {
                yaw: camera.yaw,
                pitch,
            }),
        )
    }

    pub fn steer_to(
        &mut self,
        bot: &Client,
        camera: Look,
        flags: u8,
        rotate: ThrowRotate,
        want: Option<Look>,
    ) -> Option<(f32, f32, u8)> {
        match rotate {
            ThrowRotate::Legit => {
                self.silent.drop_out();
                None
            }
            ThrowRotate::Silent => {
                let rate = self.turn;
                let next = self.silent.next(bot, camera, want, rate, Shape::Capped)?;
                Some((next.yaw, next.pitch, flags))
            }
            ThrowRotate::Snap => {
                self.silent.drop_out();
                let want = want?;
                let yaw = camera.yaw + turn::quantise(wrap_degrees(want.yaw - camera.yaw));
                let pitch = camera.pitch + turn::quantise(want.pitch - camera.pitch);
                Some((yaw, pitch.clamp(-90.0, 90.0), flags))
            }
        }
    }

    pub fn camera(
        &mut self,
        bot: &Client,
        camera: Look,
        rotate: ThrowRotate,
        pitch: Option<f32>,
        now: i64,
    ) -> Option<CameraAim> {
        self.camera_to(
            bot,
            camera,
            rotate,
            pitch.map(|pitch| Look {
                yaw: camera.yaw,
                pitch,
            }),
            now,
        )
    }

    pub fn camera_to(
        &mut self,
        bot: &Client,
        camera: Look,
        rotate: ThrowRotate,
        want: Option<Look>,
        now: i64,
    ) -> Option<CameraAim> {
        if let Some((look, until)) = self.back
            && (now >= until
                || (wrap_degrees(look.yaw - camera.yaw).abs() < BACK_NEAR
                    && (look.pitch - camera.pitch).abs() < BACK_NEAR))
        {
            self.back = None;
        }
        if rotate != ThrowRotate::Legit {
            self.back = None;
            return None;
        }
        let look = match want {
            Some(want) => Look {
                yaw: want.yaw,
                pitch: want.pitch.clamp(-CAMERA_PITCH, CAMERA_PITCH),
            },
            None => self.back?.0,
        };
        let eye = bot.eye_position().ok()?;
        let d = view_vector(look);
        Some(CameraAim {
            aim: [eye.x + d[0] * FAR, eye.y + d[1] * FAR, eye.z + d[2] * FAR],
            turn: self.turn,
        })
    }
}

pub(in crate::modules) fn camera_look(shared: &SharedMutex) -> Look {
    let st = shared.lock().unwrap();
    Look::from_camera(st.camera_yaw, st.camera_pitch)
}

pub(in crate::modules) fn aimed(bot: &Client, pitch: f32) -> bool {
    sent_view(bot).is_some_and(|(_, look)| (look.pitch - pitch).abs() <= NEAR)
}

pub(in crate::modules) fn allowed(bot: &Client, shared: &SharedMutex) -> bool {
    on_foot(shared) && !bot.component::<FallFlying>().is_ok_and(|f| **f)
}

pub(in crate::modules) fn on_foot(shared: &SharedMutex) -> bool {
    let free = {
        let st = shared.lock().unwrap();
        !crate::modules::hands_off(&st)
            && matches!(
                st.session.gamemode,
                Gamemode::Survival | Gamemode::Adventure
            )
            && !st.session.flying
    };
    free && !crate::modules::freecam::active()
        && !is_using_item()
        && crate::client::tracking::local_vehicle_id().is_none()
}

pub(in crate::modules) fn hold_hand(out: &AtomicBool, owner: Owner, busy: bool, now: i64) {
    out.store(busy, Relaxed);
    if busy {
        hands::commit(owner, now);
    }
}

pub(in crate::modules) fn find(
    bot: &Client,
    selected: u8,
    kind: ItemKind,
) -> Option<(Option<u8>, bool)> {
    find_by(bot, selected, |d| d.kind == kind)
}

pub(in crate::modules) fn find_by(
    bot: &Client,
    selected: u8,
    fits: impl Fn(&ItemStackData) -> bool,
) -> Option<(Option<u8>, bool)> {
    let inv = bot.component::<Inventory>().ok()?;
    let menu = &inv.inventory_menu;
    let stack = |i: usize| {
        menu.slot(i)
            .and_then(|st| st.as_present())
            .filter(|d| fits(d))
    };
    let (slot, data) = match stack(45) {
        Some(data) => (None, data),
        None => {
            let start = *menu.hotbar_slots_range().start();
            let slot = held_or_first(selected, |i| stack(start + i as usize).is_some())?;
            (Some(slot), stack(start + slot as usize)?)
        }
    };
    Some((slot, crate::client::cooldowns::stack_percent(data) > 0))
}

#[derive(Clone, Copy)]
pub(in crate::modules) struct Armed {
    slot: Option<u8>,
    pub ready: i64,
}

impl Armed {
    pub fn take(
        restore: &mut Option<Restore>,
        bot: &Client,
        selected: u8,
        slot: Option<u8>,
        switch: i64,
        now: i64,
    ) -> Armed {
        match slot {
            Some(i) if i != selected => {
                Restore::take(restore, bot, selected, i, now);
                Armed {
                    slot,
                    ready: now + switch,
                }
            }
            _ => Armed { slot, ready: now },
        }
    }

    pub fn lost(self, bot: &Client) -> bool {
        self.slot
            .is_some_and(|slot| !bot.selected_hotbar_slot().is_ok_and(|s| s == slot))
    }

    pub fn throw(self, bot: &Client, shared: &SharedMutex) -> bool {
        let hand = if self.slot.is_some() {
            InteractionHand::Main
        } else {
            InteractionHand::Off
        };
        module_use_item(bot, shared, hand)
    }
}

pub(crate) fn busy() -> bool {
    crate::modules::auto_potion::busy()
        || crate::modules::auto_wind_charge::busy()
        || crate::modules::pearl_catch::busy()
        || crate::modules::escape_web::busy()
        || crate::modules::auto_clutch::busy()
        || crate::modules::elytra_swap::busy()
}
