use std::collections::{HashMap, HashSet};

use bevy::input::gamepad::{GamepadAxis, GamepadButton, GamepadInput};
use bevy::math::Vec2;

#[cfg(target_os = "android")]
pub(in crate::gamepad) use live::install;

const HAT_PRESSED: f32 = 0.5;

const KEYS: [(u32, GamepadButton); 20] = [
    (19, GamepadButton::DPadUp),
    (20, GamepadButton::DPadDown),
    (21, GamepadButton::DPadLeft),
    (22, GamepadButton::DPadRight),
    (23, GamepadButton::South),
    (96, GamepadButton::South),
    (97, GamepadButton::East),
    (98, GamepadButton::C),
    (99, GamepadButton::West),
    (100, GamepadButton::North),
    (101, GamepadButton::Z),
    (102, GamepadButton::LeftTrigger),
    (103, GamepadButton::RightTrigger),
    (104, GamepadButton::LeftTrigger2),
    (105, GamepadButton::RightTrigger2),
    (106, GamepadButton::LeftThumb),
    (107, GamepadButton::RightThumb),
    (108, GamepadButton::Start),
    (109, GamepadButton::Select),
    (110, GamepadButton::Mode),
];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Motion {
    left: Vec2,
    right: Vec2,
    l2: f32,
    r2: f32,
    hat: Vec2,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Raw {
    Key { code: u32, down: bool, repeat: bool },
    Motion(Motion),
}

fn takes_key(code: u32) -> bool {
    KEYS.iter().any(|(key, _)| *key == code)
}

fn usb_id(id: i32) -> Option<u16> {
    u16::try_from(id).ok().filter(|id| *id != 0)
}

fn is_trigger(button: GamepadButton) -> bool {
    matches!(
        button,
        GamepadButton::LeftTrigger2 | GamepadButton::RightTrigger2
    )
}

fn values(motion: Motion) -> [(GamepadInput, f32); 10] {
    let on = |pressed: bool| if pressed { 1.0 } else { 0.0 };
    [
        (GamepadAxis::LeftStickX.into(), motion.left.x),
        (GamepadAxis::LeftStickY.into(), -motion.left.y),
        (GamepadAxis::RightStickX.into(), motion.right.x),
        (GamepadAxis::RightStickY.into(), -motion.right.y),
        (GamepadButton::LeftTrigger2.into(), motion.l2),
        (GamepadButton::RightTrigger2.into(), motion.r2),
        (
            GamepadButton::DPadLeft.into(),
            on(motion.hat.x < -HAT_PRESSED),
        ),
        (
            GamepadButton::DPadRight.into(),
            on(motion.hat.x > HAT_PRESSED),
        ),
        (
            GamepadButton::DPadUp.into(),
            on(motion.hat.y < -HAT_PRESSED),
        ),
        (
            GamepadButton::DPadDown.into(),
            on(motion.hat.y > HAT_PRESSED),
        ),
    ]
}

#[derive(Default)]
struct Translator {
    analog: HashSet<i32>,
    last: HashMap<(i32, GamepadInput), f32>,
}

impl Translator {
    fn translate(&mut self, batch: &[(i32, Raw)]) -> Vec<(i32, GamepadInput, f32)> {
        for (device, raw) in batch {
            if let Raw::Motion(motion) = raw
                && (motion.l2 > 0.0 || motion.r2 > 0.0)
            {
                self.analog.insert(*device);
            }
        }
        let mut out = Vec::new();
        for &(device, raw) in batch {
            match raw {
                Raw::Key { code, down, repeat } => {
                    if repeat {
                        continue;
                    }
                    let Some(&(_, button)) = KEYS.iter().find(|(key, _)| *key == code) else {
                        continue;
                    };
                    if is_trigger(button) && self.analog.contains(&device) {
                        continue;
                    }
                    let value = if down { 1.0 } else { 0.0 };
                    out.push((device, button.into(), value));
                }
                Raw::Motion(motion) => {
                    for (input, value) in values(motion) {
                        let last = self.last.entry((device, input)).or_insert(0.0);
                        if *last != value {
                            *last = value;
                            out.push((device, input, value));
                        }
                    }
                }
            }
        }
        out
    }

    fn forget(&mut self, device: i32) {
        self.last.retain(|(id, _), _| *id != device);
    }
}

#[cfg(target_os = "android")]
mod live {
    use std::collections::{HashMap, HashSet};
    use std::sync::Mutex;

    use bevy::ecs::message::{MessageReader, MessageWriter};
    use bevy::input::gamepad::{
        GamepadConnection, GamepadConnectionEvent, GamepadInput, RawGamepadAxisChangedEvent,
        RawGamepadButtonChangedEvent, RawGamepadEvent,
    };
    use bevy::math::Vec2;
    use bevy::prelude::*;
    use bevy::window::AppLifecycle;

    use jni::objects::{JObject, JString};
    use jni::{Env, JValue, jni_sig, jni_str};
    use winit::platform::android::activity::input::{
        Axis, InputEvent, KeyAction, KeyEvent, MotionEvent,
    };

    use super::{Motion, Raw, Translator, takes_key, usb_id};

    const DEVICE_PROBE_SECS: f32 = 0.5;
    const FALLBACK_NAME: &str = "Android gamepad";

    static QUEUE: Mutex<Vec<(i32, Raw)>> = Mutex::new(Vec::new());

    pub(in crate::gamepad) fn install(app: &mut App) {
        winit::platform::android::set_gamepad_hook(on_event);
        app.add_systems(
            PreUpdate,
            write_gamepad_events.before(bevy::input::InputSystems),
        );
    }

    fn on_event(event: &InputEvent<'_>) -> bool {
        match event {
            InputEvent::MotionEvent(motion) if motion.source().is_joystick_class() => {
                on_motion(motion);
                true
            }
            InputEvent::KeyEvent(key) => on_key(key),
            _ => false,
        }
    }

    fn on_motion(event: &MotionEvent<'_>) {
        if event.pointer_count() == 0 {
            return;
        }
        let pointer = event.pointer_at_index(0);
        let axis = |axis: Axis| pointer.axis_value(axis);
        let motion = Motion {
            left: Vec2::new(axis(Axis::X), axis(Axis::Y)),
            right: Vec2::new(axis(Axis::Z), axis(Axis::Rz)),
            l2: axis(Axis::Ltrigger).max(axis(Axis::Brake)),
            r2: axis(Axis::Rtrigger).max(axis(Axis::Gas)),
            hat: Vec2::new(axis(Axis::HatX), axis(Axis::HatY)),
        };
        QUEUE
            .lock()
            .unwrap()
            .push((event.device_id(), Raw::Motion(motion)));
    }

    fn on_key(event: &KeyEvent<'_>) -> bool {
        let code = u32::from(event.key_code());
        if !takes_key(code) {
            return false;
        }
        let down = match event.action() {
            KeyAction::Down => true,
            KeyAction::Up => false,
            _ => return true,
        };
        let repeat = event.repeat_count() > 0;
        QUEUE
            .lock()
            .unwrap()
            .push((event.device_id(), Raw::Key { code, down, repeat }));
        true
    }

    #[derive(Default)]
    struct Devices {
        translator: Translator,
        entities: HashMap<i32, Entity>,
        connected: HashSet<i32>,
        next_probe: f32,
    }

    fn write_gamepad_events(
        mut commands: Commands,
        mut devices: Local<Devices>,
        mut lifecycle: MessageReader<AppLifecycle>,
        mut connections: MessageWriter<GamepadConnectionEvent>,
        mut raw: MessageWriter<RawGamepadEvent>,
        time: Res<Time>,
    ) {
        let devices = &mut *devices;
        let mut batch = std::mem::take(&mut *QUEUE.lock().unwrap());
        let now = time.elapsed_secs();
        let mut gone = Vec::new();
        if lifecycle.read().any(|e| *e == AppLifecycle::Suspended) {
            batch.clear();
            gone.extend(devices.connected.iter().copied());
        } else if now >= devices.next_probe {
            devices.next_probe = now + DEVICE_PROBE_SECS;
            gone.extend(devices.connected.iter().copied().filter(|id| is_gone(*id)));
        }
        for id in gone {
            devices.connected.remove(&id);
            devices.translator.forget(id);
            let entity = devices.entities[&id];
            let event = GamepadConnectionEvent::new(entity, GamepadConnection::Disconnected);
            announce(&mut connections, &mut raw, event);
        }
        for &(id, _) in &batch {
            if devices.connected.insert(id) {
                let entity = *devices
                    .entities
                    .entry(id)
                    .or_insert_with(|| commands.spawn_empty().id());
                let event = GamepadConnectionEvent::new(entity, connection(id));
                announce(&mut connections, &mut raw, event);
            }
        }
        for (id, input, value) in devices.translator.translate(&batch) {
            let entity = devices.entities[&id];
            match input {
                GamepadInput::Button(button) => {
                    raw.write(RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(
                        entity, button, value,
                    )));
                }
                GamepadInput::Axis(axis) => {
                    raw.write(RawGamepadEvent::Axis(RawGamepadAxisChangedEvent::new(
                        entity, axis, value,
                    )));
                }
            }
        }
    }

    fn announce(
        connections: &mut MessageWriter<GamepadConnectionEvent>,
        raw: &mut MessageWriter<RawGamepadEvent>,
        event: GamepadConnectionEvent,
    ) {
        connections.write(event.clone());
        raw.write(RawGamepadEvent::Connection(event));
    }

    fn input_device<T>(
        id: i32,
        read: impl FnOnce(&mut Env<'_>, &JObject<'_>) -> jni::errors::Result<T>,
    ) -> Option<Option<T>> {
        let result = crate::platform::java::with_activity(|env, _| {
            let device = env
                .call_static_method(
                    jni_str!("android/view/InputDevice"),
                    jni_str!("getDevice"),
                    jni_sig!("(I)Landroid/view/InputDevice;"),
                    &[JValue::Int(id)],
                )?
                .l()?;
            if device.is_null() {
                return Ok(None);
            }
            read(env, &device).map(Some)
        });
        result?.ok()
    }

    fn is_gone(id: i32) -> bool {
        matches!(input_device(id, |_, _| Ok(())), Some(None))
    }

    fn connection(id: i32) -> GamepadConnection {
        let info = input_device(id, |env, device| {
            let name = env
                .call_method(
                    device,
                    jni_str!("getName"),
                    jni_sig!("()Ljava/lang/String;"),
                    &[],
                )?
                .l()?;
            let name = if name.is_null() {
                None
            } else {
                Some(env.cast_local::<JString>(name)?.try_to_string(env)?)
            };
            let vendor = env
                .call_method(device, jni_str!("getVendorId"), jni_sig!("()I"), &[])?
                .i()?;
            let product = env
                .call_method(device, jni_str!("getProductId"), jni_sig!("()I"), &[])?
                .i()?;
            Ok((name, usb_id(vendor), usb_id(product)))
        });
        let (name, vendor_id, product_id) = info.flatten().unwrap_or((None, None, None));
        GamepadConnection::Connected {
            name: name.unwrap_or_else(|| FALLBACK_NAME.to_string()),
            vendor_id,
            product_id,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(device: i32, code: u32, down: bool) -> (i32, Raw) {
        (
            device,
            Raw::Key {
                code,
                down,
                repeat: false,
            },
        )
    }

    fn motion(device: i32, motion: Motion) -> (i32, Raw) {
        (device, Raw::Motion(motion))
    }

    fn button(device: i32, button: GamepadButton, value: f32) -> (i32, GamepadInput, f32) {
        (device, button.into(), value)
    }

    fn axis(device: i32, axis: GamepadAxis, value: f32) -> (i32, GamepadInput, f32) {
        (device, axis.into(), value)
    }

    #[test]
    fn the_buttons_map_by_position_and_the_d_pad_centre_is_south() {
        let mut t = Translator::default();
        let codes = [96, 97, 99, 100, 102, 104, 108, 19, 22, 23];
        let batch: Vec<_> = codes.iter().map(|code| key(1, *code, true)).collect();
        assert_eq!(
            t.translate(&batch),
            [
                button(1, GamepadButton::South, 1.0),
                button(1, GamepadButton::East, 1.0),
                button(1, GamepadButton::West, 1.0),
                button(1, GamepadButton::North, 1.0),
                button(1, GamepadButton::LeftTrigger, 1.0),
                button(1, GamepadButton::LeftTrigger2, 1.0),
                button(1, GamepadButton::Start, 1.0),
                button(1, GamepadButton::DPadUp, 1.0),
                button(1, GamepadButton::DPadRight, 1.0),
                button(1, GamepadButton::South, 1.0),
            ]
        );
        assert_eq!(
            t.translate(&[key(1, 97, false)]),
            [button(1, GamepadButton::East, 0.0)]
        );
    }

    #[test]
    fn a_repeated_key_writes_nothing() {
        let mut t = Translator::default();
        let repeat = Raw::Key {
            code: 96,
            down: true,
            repeat: true,
        };
        assert!(t.translate(&[(1, repeat)]).is_empty());
    }

    #[test]
    fn the_sticks_keep_x_and_flip_y() {
        let mut t = Translator::default();
        let tilted = Motion {
            left: Vec2::new(0.5, -1.0),
            right: Vec2::new(-0.25, 0.75),
            ..Motion::default()
        };
        assert_eq!(
            t.translate(&[motion(1, tilted)]),
            [
                axis(1, GamepadAxis::LeftStickX, 0.5),
                axis(1, GamepadAxis::LeftStickY, 1.0),
                axis(1, GamepadAxis::RightStickX, -0.25),
                axis(1, GamepadAxis::RightStickY, -0.75),
            ]
        );
    }

    #[test]
    fn the_hat_presses_the_d_pad() {
        let mut t = Translator::default();
        let hat = |x: f32, y: f32| Motion {
            hat: Vec2::new(x, y),
            ..Motion::default()
        };
        assert_eq!(
            t.translate(&[motion(1, hat(-1.0, 1.0))]),
            [
                button(1, GamepadButton::DPadLeft, 1.0),
                button(1, GamepadButton::DPadDown, 1.0),
            ]
        );
        assert_eq!(
            t.translate(&[motion(1, hat(0.4, -1.0))]),
            [
                button(1, GamepadButton::DPadLeft, 0.0),
                button(1, GamepadButton::DPadUp, 1.0),
                button(1, GamepadButton::DPadDown, 0.0),
            ]
        );
    }

    #[test]
    fn an_unchanged_axis_writes_nothing() {
        let mut t = Translator::default();
        assert!(t.translate(&[motion(1, Motion::default())]).is_empty());
        let tilted = Motion {
            left: Vec2::new(0.3, 0.0),
            ..Motion::default()
        };
        assert_eq!(t.translate(&[motion(1, tilted)]).len(), 1);
        assert!(t.translate(&[motion(1, tilted)]).is_empty());
    }

    #[test]
    fn an_analog_trigger_ignores_its_key() {
        let mut t = Translator::default();
        let pulled = Motion {
            r2: 0.2,
            ..Motion::default()
        };
        assert_eq!(
            t.translate(&[key(7, 105, true), key(7, 96, true), motion(7, pulled)]),
            [
                button(7, GamepadButton::South, 1.0),
                button(7, GamepadButton::RightTrigger2, 0.2),
            ]
        );
        assert!(t.translate(&[key(7, 105, false)]).is_empty());
    }

    #[test]
    fn only_the_gamepad_that_moved_a_trigger_axis_has_analog_triggers() {
        let mut t = Translator::default();
        assert_eq!(
            t.translate(&[key(7, 105, true)]),
            [button(7, GamepadButton::RightTrigger2, 1.0)]
        );
        let pulled = Motion {
            r2: 0.2,
            ..Motion::default()
        };
        assert_eq!(
            t.translate(&[motion(7, pulled), key(7, 104, true), key(8, 104, true)]),
            [
                button(7, GamepadButton::RightTrigger2, 0.2),
                button(8, GamepadButton::LeftTrigger2, 1.0),
            ]
        );
    }

    #[test]
    fn a_d_pad_key_is_not_undone_by_a_stick_motion() {
        let mut t = Translator::default();
        assert_eq!(
            t.translate(&[key(1, 19, true)]),
            [button(1, GamepadButton::DPadUp, 1.0)]
        );
        let tilted = Motion {
            left: Vec2::new(0.5, 0.0),
            ..Motion::default()
        };
        assert_eq!(
            t.translate(&[motion(1, tilted)]),
            [axis(1, GamepadAxis::LeftStickX, 0.5)]
        );
    }

    #[test]
    fn a_forgotten_gamepad_sends_its_held_values_again_and_keeps_its_analog_triggers() {
        let mut t = Translator::default();
        let held = Motion {
            left: Vec2::new(0.3, 0.0),
            l2: 0.5,
            ..Motion::default()
        };
        let sent = [
            axis(1, GamepadAxis::LeftStickX, 0.3),
            button(1, GamepadButton::LeftTrigger2, 0.5),
        ];
        assert_eq!(t.translate(&[motion(1, held)]), sent);
        t.forget(1);
        assert_eq!(t.translate(&[motion(1, held)]), sent);
        assert!(t.translate(&[key(1, 104, true)]).is_empty());
    }

    #[test]
    fn only_the_d_pad_and_button_key_codes_are_taken() {
        assert!(takes_key(19));
        assert!(takes_key(23));
        assert!(takes_key(96));
        assert!(takes_key(110));
        assert!(!takes_key(4));
        assert!(!takes_key(24));
        assert!(!takes_key(95));
        assert!(!takes_key(111));
    }

    #[test]
    fn a_zero_usb_id_is_unknown() {
        assert_eq!(usb_id(0), None);
        assert_eq!(usb_id(-1), None);
        assert_eq!(usb_id(0x045e), Some(0x045e));
    }
}
