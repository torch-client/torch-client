mod net;
mod playback;
mod proto;

use std::sync::atomic::{AtomicBool, Ordering};

use azalea::Client;
use azalea_protocol::packets::game::ClientboundGamePacket;
use azalea_protocol::packets::game::s_custom_payload::ServerboundCustomPayload;
use parking_lot::Mutex;

use crate::audio;
use net::Session;
use proto::{Secret, Version};

const SETTLE_TICKS: u32 = 10;

static ENABLED: AtomicBool = AtomicBool::new(false);

pub(crate) fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

static STATE: Mutex<State> = Mutex::new(State::EMPTY);

struct State {
    configured: Option<Version>,
    announced: Option<Version>,
    ask_in: Option<u32>,
    asked: Option<Version>,
    secret: Option<Vec<u8>>,
    used: bool,
    session: Option<Session>,
}

impl State {
    const EMPTY: State = State {
        configured: None,
        announced: None,
        ask_in: None,
        asked: None,
        secret: None,
        used: false,
        session: None,
    };

    fn announce(&mut self, version: Option<Version>) {
        if version <= self.announced {
            return;
        }
        self.announced = version;
        if self.asked.is_none() {
            self.ask_in.get_or_insert(SETTLE_TICKS);
        }
    }

    fn clear(&mut self) {
        if self.session.is_some() {
            audio::set_live(None);
        }
        *self = State::EMPTY;
    }
}

pub(crate) fn config_payload(channel: &str, data: &[u8]) {
    if channel == proto::REGISTER {
        let version = Version::announced(data);
        let mut state = STATE.lock();
        state.configured = state.configured.max(version);
    }
}

pub(crate) fn packet(packet: &ClientboundGamePacket) {
    match packet {
        ClientboundGamePacket::Login(_) => {
            let mut state = STATE.lock();
            let configured = state.configured;
            state.clear();
            state.announce(configured);
        }
        ClientboundGamePacket::CustomPayload(p) => match p.identifier.to_string().as_str() {
            proto::REGISTER => STATE.lock().announce(Version::announced(&p.data)),
            proto::SECRET => {
                let mut state = STATE.lock();
                state.secret = Some(p.data.to_vec());
                state.used = false;
            }
            _ => {}
        },
        _ => {}
    }
}

pub(crate) enum Status {
    Absent,
    Off,
    Connecting,
    Connected,
}

pub(crate) fn status() -> Status {
    if azalea::join::USE_TRANSPORT.load(Ordering::Relaxed) {
        return Status::Absent;
    }
    let state = STATE.lock();
    if state.announced.is_none() {
        Status::Absent
    } else if !ENABLED.load(Ordering::Relaxed) {
        Status::Off
    } else if state.session.as_ref().is_some_and(Session::connected) {
        Status::Connected
    } else {
        Status::Connecting
    }
}

enum Work {
    Nothing,
    Ask(Version),
    Connect(Version, Vec<u8>),
    Leave(Version),
}

pub(crate) fn tick(bot: &Client) {
    if azalea::join::USE_TRANSPORT.load(Ordering::Relaxed) {
        return;
    }
    let (work, mix) = {
        let mut state = STATE.lock();
        (
            state.work(ENABLED.load(Ordering::Relaxed)),
            state.session.as_ref().map(|session| session.mix.clone()),
        )
    };
    match work {
        Work::Nothing => {}
        Work::Ask(version) => {
            crate::log_info!("voice", "the server has voice chat, {version:?}");
            send(bot, proto::REGISTER, proto::register());
            send(bot, proto::REQUEST_SECRET, version.request());
        }
        Work::Connect(version, secret) => connect(bot, version, &secret),
        Work::Leave(version) => {
            let (channel, data) = version.own_state(false);
            send(bot, channel, data);
        }
    }
    if let Some(mix) = mix {
        for speaker in mix.speakers() {
            let entity = bot.entity_by_uuid(uuid::Uuid::from_u128(speaker));
            let eyes = entity.and_then(|entity| entity.eye_position().ok());
            mix.place(speaker, eyes.map(|eyes| [eyes.x, eyes.y, eyes.z]));
        }
    }
}

impl State {
    fn work(&mut self, enabled: bool) -> Work {
        if let Some(ticks @ 1..) = self.ask_in {
            self.ask_in = Some(ticks - 1);
        }
        if !enabled {
            self.used = false;
            if self.session.take().is_some() {
                audio::set_live(None);
                return self.asked.map_or(Work::Nothing, Work::Leave);
            }
            return Work::Nothing;
        }
        if self.ask_in == Some(0) {
            self.ask_in = None;
            self.asked = self.announced;
            self.secret = None;
            return self.asked.map_or(Work::Nothing, Work::Ask);
        }
        match (self.asked, &self.secret) {
            (Some(version), Some(secret)) if !self.used => {
                self.used = true;
                Work::Connect(version, secret.clone())
            }
            _ => Work::Nothing,
        }
    }
}

fn connect(bot: &Client, version: Version, secret: &[u8]) {
    let Some(secret) = Secret::read(version, secret) else {
        crate::log_warn!("voice", "the server's voice secret will not read");
        return;
    };
    let game = match bot.component::<azalea::join::ConnectOpts>() {
        Ok(opts) => opts.address.socket.ip().to_string(),
        Err(_) => return,
    };
    let Some(session) = Session::start(secret, game) else {
        return;
    };
    let (channel, data) = version.own_state(true);
    send(bot, channel, data);

    let mix = session.mix.clone();
    let mut state = STATE.lock();
    if state.asked != Some(version) {
        return;
    }
    state.session = Some(session);
    audio::set_live(Some(mix));
}

fn send(bot: &Client, channel: &str, data: Vec<u8>) {
    bot.write_packet(ServerboundCustomPayload {
        identifier: channel.into(),
        data: data.into(),
    });
}

pub(crate) fn disconnected() {
    STATE.lock().clear();
}
