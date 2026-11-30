use bevy::input::gamepad::GamepadButton;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PadAction {
    Jump,
    Sneak,
    Sprint,
    Attack,
    Use,
    PickBlock,
    Inventory,
    SwapOffhand,
    Drop,
    HotbarPrevious,
    HotbarNext,
    Perspective,
    Chat,
    PlayerList,
    Pause,
}

const DEFAULTS: [(PadAction, GamepadButton); 15] = [
    (PadAction::Jump, GamepadButton::South),
    (PadAction::Sneak, GamepadButton::RightThumb),
    (PadAction::Sprint, GamepadButton::LeftThumb),
    (PadAction::Attack, GamepadButton::RightTrigger2),
    (PadAction::Use, GamepadButton::LeftTrigger2),
    (PadAction::PickBlock, GamepadButton::DPadDown),
    (PadAction::Inventory, GamepadButton::North),
    (PadAction::SwapOffhand, GamepadButton::West),
    (PadAction::Drop, GamepadButton::East),
    (PadAction::HotbarPrevious, GamepadButton::LeftTrigger),
    (PadAction::HotbarNext, GamepadButton::RightTrigger),
    (PadAction::Perspective, GamepadButton::DPadUp),
    (PadAction::Chat, GamepadButton::DPadRight),
    (PadAction::PlayerList, GamepadButton::Select),
    (PadAction::Pause, GamepadButton::Start),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Profile {
    pub(super) binds: [GamepadButton; DEFAULTS.len()],
    pub move_deadzone_pct: u32,
    pub look_deadzone_pct: u32,
    pub trigger_point_pct: u32,
    pub look_curve_tenths: u32,
}

impl Profile {
    pub(crate) const DEFAULT: Profile = {
        let mut binds = [GamepadButton::South; DEFAULTS.len()];
        let mut i = 0;
        while i < DEFAULTS.len() {
            binds[i] = DEFAULTS[i].1;
            i += 1;
        }
        Profile {
            binds,
            move_deadzone_pct: 30,
            look_deadzone_pct: 12,
            trigger_point_pct: 50,
            look_curve_tenths: 20,
        }
    };

    pub(crate) fn button(&self, action: PadAction) -> GamepadButton {
        self.binds[action as usize]
    }

    pub(crate) fn move_deadzone(&self) -> f32 {
        self.move_deadzone_pct as f32 / 100.0
    }

    pub(crate) fn look_deadzone(&self) -> f32 {
        self.look_deadzone_pct as f32 / 100.0
    }

    pub(crate) fn trigger_point(&self) -> f32 {
        self.trigger_point_pct as f32 / 100.0
    }

    pub(crate) fn look_exponent(&self) -> f32 {
        self.look_curve_tenths as f32 / 10.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_action_starts_on_its_own_button() {
        let profile = Profile::DEFAULT;
        for (i, (action, button)) in DEFAULTS.into_iter().enumerate() {
            assert_eq!(action as usize, i, "{action:?}");
            assert_eq!(profile.button(action), button);
            for (other, taken) in &DEFAULTS[i + 1..] {
                assert_ne!(button, *taken, "{action:?} and {other:?}");
            }
        }
    }
}
