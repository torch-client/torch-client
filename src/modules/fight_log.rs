use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt::Write as _;
use std::io::Write as _;
use std::sync::{LazyLock, Mutex};

use azalea::Client;
use azalea::block::BlockTrait;
use azalea::ecs::observer::On;
use azalea::local_player::WorldHolder;
use azalea::packet::game::SendGamePacketEvent;
use azalea::player::GameProfileComponent;
use azalea_core::position::BlockPos;
use azalea_protocol::packets::game::s_interact::InteractionHand;
use azalea_protocol::packets::game::{ClientboundGamePacket, ServerboundGamePacket};
use azalea_registry::builtin::{EntityKind, ItemKind};
use azalea_world::World;

use super::registry::{Id, Kind as SettingKind, fight_log as setting, modules};
use super::sent::{distance, sent_view};
use super::{Edge, Phase, Value, store};
use crate::client::tracking::{client_ticks, local_entity_id};
use crate::platform::time::{epoch_ms, unix_time};
use crate::session::{SharedMutex, SlotStack};

const TIME_TOKEN: &str = "[unixtimestamp]";
const SETTLE: i64 = 3;
const FOLLOW: f64 = 32.0;
const NEAR: f64 = 16.0;
const BLOCKS_NEAR: f64 = 8.0;
const TARGETS: usize = 3;
const REMEMBER: i64 = 200;
const ANSWER: i64 = 40;
const REASON_TICKS: i64 = 45;
const SAME_BLAST_MS: u64 = 150;
const EVENT_DEATH: u8 = 3;
const EVENT_TOTEM: u8 = 35;

static EDGE: Edge = Edge::new(Id::FightLog);

static LOG: LazyLock<Mutex<Log>> = LazyLock::new(Default::default);

enum Kind {
    Line,
    State { offhand_totem: bool, totems: u32 },
    Reason { module: String },
    Hurt { amount: f32, source: String },
    OtherHurt { ours: bool, explosion: bool },
    Attack,
    Pop { ours: bool },
    OtherDeath,
    Placed { item: &'static str, shown: bool },
    Unanswered { item: &'static str },
    CartClick,
    CartSeen,
    CartBlast,
    Setback,
}

struct Entry {
    ms: u64,
    tick: i64,
    kind: Kind,
    text: String,
}

struct Known {
    label: String,
    pos: [f64; 3],
    step: [f64; 3],
    on_ground: bool,
    seen: i64,
}

struct Click {
    seq: u32,
    tick: i64,
    item: &'static str,
    cells: [BlockPos; 2],
    shown: [Option<&'static str>; 2],
}

#[derive(Default)]
struct Log {
    entries: VecDeque<Entry>,
    known: HashMap<i32, Known>,
    me: [f64; 3],
    hotbar: [&'static str; 10],
    selected: usize,
    clicks: Vec<Click>,
    cart_clicks: Vec<(i64, BlockPos)>,
    carts: HashMap<i32, [f64; 3]>,
    last_hit: Option<(u64, String)>,
    health: Option<f32>,
    dying: Option<(i64, Option<String>)>,
    reported: bool,
    on: Vec<&'static str>,
    active: Vec<&'static str>,
}

impl Log {
    fn push(&mut self, kind: Kind, text: impl Into<String>) {
        self.entries.push_back(Entry {
            ms: epoch_ms(),
            tick: client_ticks(),
            kind,
            text: text.into(),
        });
    }

    fn line(&mut self, text: impl Into<String>) {
        self.push(Kind::Line, text);
    }

    fn name(&self, id: i32) -> String {
        if id == local_entity_id() {
            return "me".to_string();
        }
        self.known
            .get(&id)
            .map_or_else(|| format!("#{id}"), |k| format!("{} #{id}", k.label))
    }

    fn near(&self, at: [f64; 3], blocks: f64) -> bool {
        distance(self.me, at) <= blocks
    }

    fn held(&self, hand: InteractionHand) -> &'static str {
        match hand {
            InteractionHand::MainHand => self.hotbar[self.selected.min(8)],
            InteractionHand::OffHand => self.hotbar[9],
        }
    }

    fn die(&mut self, message: Option<String>) {
        if self.reported {
            return;
        }
        match &mut self.dying {
            Some((_, known)) => *known = message.or(known.take()),
            None => {
                self.line("DIED");
                self.dying = Some((client_ticks(), message));
            }
        }
    }

    fn fought(&self) -> bool {
        self.entries.iter().any(|e| {
            matches!(
                e.kind,
                Kind::Hurt { .. } | Kind::Attack | Kind::OtherHurt { ours: true, .. }
            )
        })
    }
}

fn enabled() -> bool {
    store().enabled(Id::FightLog)
}

fn short(id: &'static str) -> &'static str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

fn cell(p: BlockPos) -> String {
    format!("{} {} {}", p.x, p.y, p.z)
}

fn point(p: [f64; 3]) -> String {
    format!("{:.2} {:.2} {:.2}", p[0], p[1], p[2])
}

fn stack(s: &SlotStack) -> String {
    if s.item.is_empty() {
        return "-".to_string();
    }
    let mut out = s.item.to_string();
    if s.count > 1 {
        let _ = write!(out, " x{}", s.count);
    }
    if s.max_damage > 0 {
        let _ = write!(
            out,
            " {}/{}",
            s.max_damage.saturating_sub(s.damage),
            s.max_damage
        );
    }
    out
}

pub(super) fn note(text: &str) {
    if !enabled() {
        return;
    }
    let module = text.split_once(':').map_or("other", |(m, _)| m).to_string();
    LOG.lock().unwrap().push(Kind::Reason { module }, text);
}

pub(crate) fn sent(event: On<SendGamePacketEvent>) {
    if !enabled() {
        return;
    }
    use ServerboundGamePacket as P;
    let mut log = LOG.lock().unwrap();
    match &event.packet {
        P::Attack(p) => {
            let text = format!("sent attack {}", log.name(p.entity_id.0));
            log.push(Kind::Attack, text);
        }
        P::Interact(p) => {
            let text = format!("sent interact {}", log.name(p.entity_id.0));
            log.line(text);
        }
        P::UseItemOn(p) => {
            let item = log.held(p.hand);
            let hit = &p.block_hit;
            let front = hit.block_pos.offset_with_direction(hit.direction);
            let text = format!(
                "sent use {item} on {} {:?} (seq {})",
                cell(hit.block_pos),
                hit.direction,
                p.seq
            );
            let tick = client_ticks();
            if item == "tnt_minecart" {
                log.cart_clicks.push((tick, hit.block_pos));
                log.push(Kind::CartClick, text);
            } else {
                log.line(text);
            }
            log.clicks.push(Click {
                seq: p.seq,
                tick,
                item,
                cells: [hit.block_pos, front],
                shown: [None; 2],
            });
        }
        P::UseItem(p) => {
            let text = format!(
                "sent use {} in the air, yaw {:.1} pitch {:.1}",
                log.held(p.hand),
                p.y_rot,
                p.x_rot
            );
            log.line(text);
        }
        P::PlayerAction(p) => log.line(format!("sent {:?} at {}", p.action, cell(p.pos))),
        P::SetCarriedItem(p) => {
            log.selected = p.slot as usize;
            let item = log.hotbar[log.selected.min(8)];
            log.line(format!("sent slot {} ({item})", p.slot + 1));
        }
        P::ContainerClick(p) => log.line(format!(
            "sent inventory click {:?} slot {} button {} (window {})",
            p.click_type, p.slot_num, p.button_num, p.container_id
        )),
        _ => {}
    }
}

pub(crate) fn packet(world: &WorldHolder, packet: &ClientboundGamePacket) {
    if !enabled() {
        return;
    }
    use ClientboundGamePacket as P;
    match packet {
        P::DamageEvent(p) => {
            let source = damage_type(world, p.source_type_id);
            let me = local_entity_id();
            let (cause, direct) = (
                p.source_cause_id.0.map(|i| i.0),
                p.source_direct_id.0.map(|i| i.0),
            );
            let mut log = LOG.lock().unwrap();
            let mut by = source.clone();
            if let Some(id) = cause {
                let _ = write!(by, " by {}", log.name(id));
            }
            if let Some(id) = direct.filter(|d| Some(*d) != cause) {
                let _ = write!(by, " through {}", log.name(id));
            }
            if p.entity_id.0 == me {
                log.line(format!("I was hit: {by}"));
                log.last_hit = Some((epoch_ms(), by));
            } else if log.known.contains_key(&p.entity_id.0) {
                let text = format!("{} was hit: {by}", log.name(p.entity_id.0));
                let explosion = source.contains("explosion");
                log.push(
                    Kind::OtherHurt {
                        ours: cause == Some(me),
                        explosion,
                    },
                    text,
                );
            }
        }
        P::SetHealth(p) => {
            let mut log = LOG.lock().unwrap();
            let before = log.health.replace(p.health);
            if let Some(before) = before
                && p.health < before
            {
                let now = epoch_ms();
                let source = match &log.last_hit {
                    Some((at, by)) if now - at <= 1000 => by.clone(),
                    _ => "unknown".to_string(),
                };
                let amount = before - p.health;
                let text = format!(
                    "health {before:.1} -> {:.1} (-{amount:.1}) from {source}",
                    p.health
                );
                log.push(Kind::Hurt { amount, source }, text);
            }
            if p.health <= 0.0 {
                log.die(None);
            } else {
                log.reported = false;
            }
        }
        P::PlayerCombatKill(p) if p.player_id.0 == local_entity_id() => {
            let message = p.message.to_string();
            LOG.lock().unwrap().die(Some(message));
        }
        P::EntityEvent(p) if matches!(p.event_id, EVENT_TOTEM | EVENT_DEATH) => {
            let id = p.entity_id.0;
            let ours = id == local_entity_id();
            let mut log = LOG.lock().unwrap();
            let name = log.name(id);
            if p.event_id == EVENT_TOTEM {
                log.push(Kind::Pop { ours }, format!("{name} popped a totem"));
            } else if !ours && log.known.contains_key(&id) {
                log.push(Kind::OtherDeath, format!("{name} died"));
            }
        }
        P::Explode(p) => {
            let at = [p.center.x, p.center.y, p.center.z];
            let mut log = LOG.lock().unwrap();
            if !log.near(at, NEAR) {
                return;
            }
            let cart = log
                .carts
                .iter()
                .find(|(_, pos)| distance(**pos, at) <= 2.0)
                .map(|(id, _)| *id);
            let mut text = format!(
                "explosion at {}, radius {:.1}, {:.1} blocks from me",
                point(at),
                p.radius,
                distance(log.me, at)
            );
            match cart {
                Some(id) => {
                    log.carts.remove(&id);
                    let _ = write!(text, ", my minecart #{id}");
                    log.push(Kind::CartBlast, text);
                }
                None => log.line(text),
            }
        }
        P::AddEntity(p) => {
            let at = [p.position.x, p.position.y, p.position.z];
            let id = p.id.0;
            let now = client_ticks();
            let mut log = LOG.lock().unwrap();
            let label = short(p.entity_type.to_str());
            log.known.insert(
                id,
                Known {
                    label: label.to_string(),
                    pos: at,
                    step: [0.0; 3],
                    on_ground: false,
                    seen: now,
                },
            );
            if !log.near(at, NEAR) || matches!(label, "item" | "experience_orb") {
                return;
            }
            let mut text = format!("appeared: {label} #{id} at {}", point(at));
            let ours = p.entity_type == EntityKind::TntMinecart
                && log.cart_clicks.iter().any(|(_, c)| {
                    distance(
                        [f64::from(c.x) + 0.5, f64::from(c.y), f64::from(c.z) + 0.5],
                        at,
                    ) <= 2.0
                });
            if ours {
                log.cart_clicks.remove(0);
                log.carts.insert(id, at);
                text.push_str(", mine");
                log.push(Kind::CartSeen, text);
            } else {
                log.line(text);
            }
        }
        P::RemoveEntities(p) => {
            let mut log = LOG.lock().unwrap();
            for id in &p.entity_ids {
                let logged = log.known.get(&id.0).is_some_and(|k| {
                    log.near(k.pos, NEAR) && !matches!(k.label.as_str(), "item" | "experience_orb")
                });
                if logged {
                    let text = format!("gone: {}", log.name(id.0));
                    log.line(text);
                }
            }
        }
        P::SetEquipment(p) => {
            let mut log = LOG.lock().unwrap();
            let Some(known) = log.known.get(&p.entity_id.0) else {
                return;
            };
            if !log.near(known.pos, NEAR) {
                return;
            }
            let mut text = format!("{} equips", log.name(p.entity_id.0));
            for (slot, item) in &p.slots.slots {
                let item = if item.is_present() {
                    short(item.kind().to_str())
                } else {
                    "-"
                };
                let _ = write!(text, " {slot:?}={item}");
            }
            log.line(text);
        }
        P::BlockUpdate(p) => {
            let block = short(p.block_state.as_block_kind().to_str());
            let mut log = LOG.lock().unwrap();
            let mut answer = false;
            for click in &mut log.clicks {
                for i in 0..2 {
                    if click.cells[i] == p.pos {
                        click.shown[i] = Some(block);
                        answer = true;
                    }
                }
            }
            let at = [
                f64::from(p.pos.x) + 0.5,
                f64::from(p.pos.y) + 0.5,
                f64::from(p.pos.z) + 0.5,
            ];
            if !answer && log.near(at, BLOCKS_NEAR) {
                log.line(format!("block {} is now {block}", cell(p.pos)));
            }
        }
        P::BlockChangedAck(p) => {
            let mut log = LOG.lock().unwrap();
            let now = client_ticks();
            let (done, left): (Vec<_>, Vec<_>) = std::mem::take(&mut log.clicks)
                .into_iter()
                .partition(|c| c.seq <= p.seq);
            log.clicks = left;
            for c in done {
                let shown = c.shown.contains(&Some(c.item));
                let text = format!(
                    "server answered {} (seq {}) after {} ticks: {} is {}, {} is {}",
                    c.item,
                    c.seq,
                    now - c.tick,
                    cell(c.cells[0]),
                    c.shown[0].unwrap_or("not sent"),
                    cell(c.cells[1]),
                    c.shown[1].unwrap_or("not sent"),
                );
                log.push(
                    Kind::Placed {
                        item: c.item,
                        shown,
                    },
                    text,
                );
            }
        }
        P::PlayerPosition(p) => {
            let to = &p.change.pos;
            let text = format!(
                "server moved me: {:.2} {:.2} {:.2}, relative {:?}",
                to.x, to.y, to.z, p.relative
            );
            LOG.lock().unwrap().push(Kind::Setback, text);
        }
        _ => {}
    }
}

fn damage_type(world: &WorldHolder, id: u32) -> String {
    use azalea_core::data_registry::DataRegistryWithKey;
    use azalea_registry::DataRegistry;

    let world = world.shared.read();
    azalea_registry::data::DamageKind::new_raw(id)
        .key_owned(&world.registries)
        .map_or_else(
            || format!("type {id}"),
            |key| {
                azalea_registry::DataRegistryKey::into_ident(key)
                    .path()
                    .to_string()
            },
        )
}

pub(crate) fn disconnected() {
    let mut log = std::mem::take(&mut *LOG.lock().unwrap());
    if !enabled() {
        return;
    }
    let died = log.dying.take();
    if died.is_some() || log.fought() {
        let end = died.map_or(End::Left, |(_, message)| End::Died(message));
        write_file(&path(), &report(&log.entries, &end));
    }
}

pub(crate) fn tick(bot: &Client, shared: &SharedMutex) {
    match EDGE.poll(store()) {
        Phase::Off => return,
        Phase::Started => *LOG.lock().unwrap() = Log::default(),
        Phase::Stopped => {
            let log = std::mem::take(&mut *LOG.lock().unwrap());
            if log.fought() {
                save(&log.entries, &End::Off);
            }
            return;
        }
        Phase::Running => {}
    }

    let now = client_ticks();
    let uuid = bot
        .component::<GameProfileComponent>()
        .map(|p| p.0.uuid.as_u128())
        .unwrap_or_default();
    let view = sent_view(bot);
    let count = |item| super::place::stock::count(bot, item);
    let totems = count(ItemKind::TotemOfUndying);
    let supplies = format!(
        "totems {totems}, carts {}, rails {}, webs {}, crystals {}, obsidian {}, gapples {}, pearls {}",
        count(ItemKind::TntMinecart),
        count(ItemKind::Rail),
        count(ItemKind::Cobweb),
        count(ItemKind::EndCrystal),
        count(ItemKind::Obsidian),
        count(ItemKind::GoldenApple) + count(ItemKind::EnchantedGoldenApple),
        count(ItemKind::EnderPearl),
    );

    struct Player {
        id: i32,
        pos: [f64; 3],
        text: String,
    }
    let (me, dead, hotbar, selected, state, mut players) = {
        let st = shared.lock().unwrap();
        if !st.in_world {
            return;
        }
        let s = &st.session;
        let me = s.player_pos;
        let mut hotbar = [""; 10];
        for (to, from) in hotbar.iter_mut().zip(s.hotbar.iter()) {
            *to = from.item;
        }
        let empty = SlotStack::default();
        let slot = |i: usize| s.hotbar.get(i).unwrap_or(&empty);
        let ping = s
            .tab_list
            .rows
            .iter()
            .find(|r| r.uuid == uuid)
            .map_or(-1, |r| r.latency);
        let mut state = format!(
            "me hp {:.1}+{:.1} food {} ping {ping} at {} hand {} [{}] offhand {} armor {}",
            s.health,
            s.health_display.absorption,
            s.food,
            point(me),
            s.hotbar_selected + 1,
            stack(slot(s.hotbar_selected as usize)),
            stack(slot(9)),
            s.health_display.armor,
        );
        for e in &s.active_effects {
            let _ = write!(state, " {}{}({})", e.id, e.amplifier + 1, e.duration);
        }
        if s.use_held {
            state.push_str(" use button held");
        }
        if st.screen_open {
            state.push_str(" screen open");
        }
        let mut players: Vec<Player> = s
            .other_players
            .iter()
            .map(|p| {
                let mut text = p.username.clone();
                if super::friends::is_friend(&p.username) {
                    text.push_str(" (friend)");
                }
                match p.health {
                    Some(h) => {
                        let _ = write!(text, " hp {h:.1}/{:.0}", p.max_health);
                    }
                    None => text.push_str(" hp ?"),
                }
                if let Some(hands) = &p.hands {
                    let _ = write!(text, " holds {} and {}", stack(&hands[0]), stack(&hands[1]));
                }
                if let Some(armor) = &p.armor {
                    let worn: Vec<String> = armor.iter().map(stack).collect();
                    let _ = write!(text, " wears {}", worn.join(", "));
                }
                Player {
                    id: p.id,
                    pos: p.anim.position(1.0),
                    text,
                }
            })
            .collect();
        players.sort_by(|a, b| distance(me, a.pos).total_cmp(&distance(me, b.pos)));
        (me, s.dead, hotbar, s.hotbar_selected, state, players)
    };
    players.retain(|p| distance(me, p.pos) <= FOLLOW);
    players.truncate(TARGETS);

    let mut around: Vec<(i32, String, [f64; 3], bool)> = Vec::new();
    super::nearby::each(bot, |e| {
        let b = &e.physics.bounding_box;
        let pos = [
            (b.min.x + b.max.x) * 0.5,
            b.min.y,
            (b.min.z + b.max.z) * 0.5,
        ];
        if distance(me, pos) > FOLLOW {
            return;
        }
        let name = e
            .world
            .get::<GameProfileComponent>(e.entity)
            .map(|p| p.0.name.clone());
        let label = name.unwrap_or_else(|| short(e.kind.to_str()).to_string());
        around.push((e.id, label, pos, e.physics.on_ground()));
    });

    let (my_cells, their_cells) = match bot.world() {
        Ok(world) => {
            let w = world.read();
            (
                inside(&w, me),
                players.iter().map(|p| inside(&w, p.pos)).collect(),
            )
        }
        Err(_) => (String::new(), vec![String::new(); players.len()]),
    };

    let active: Vec<&'static str> = [
        (super::auto_web::working(), "AutoWeb placing"),
        (super::auto_cart::drawing(), "AutoCart drawing"),
        (super::auto_anchor::working(), "AutoAnchor working"),
        (super::crystal_aura::busy(), "CrystalAura busy"),
        (super::auto_eat::eating(), "AutoEat eating"),
        (super::throws::busy(), "a throw or EscapeWeb busy"),
        (super::freecam::active(), "Freecam"),
        (crate::play::interaction::is_using_item(), "using an item"),
    ]
    .into_iter()
    .filter_map(|(on, name)| on.then_some(name))
    .collect();
    let on: Vec<&'static str> = modules()
        .filter(|m| store().enabled(m.id))
        .map(|m| m.name)
        .collect();
    let window = (store().num(setting::SECONDS) * 1000.0) as u64;

    let mut guard = LOG.lock().unwrap();
    let log = &mut *guard;
    log.me = me;
    log.hotbar = hotbar;
    log.selected = selected as usize;
    for (id, label, pos, on_ground) in around {
        let step = log
            .known
            .get(&id)
            .map_or([0.0; 3], |k| std::array::from_fn(|i| pos[i] - k.pos[i]));
        if let Some(cart) = log.carts.get_mut(&id) {
            *cart = pos;
        }
        log.known.insert(
            id,
            Known {
                label,
                pos,
                step,
                on_ground,
                seen: now,
            },
        );
    }
    log.known.retain(|_, k| now - k.seen <= REMEMBER);
    log.cart_clicks.retain(|(at, _)| now - at <= ANSWER);
    let (late, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut log.clicks)
        .into_iter()
        .partition(|c| now - c.tick > ANSWER);
    log.clicks = waiting;
    for c in late {
        log.push(
            Kind::Unanswered { item: c.item },
            format!("no answer to {} (seq {})", c.item, c.seq),
        );
    }

    if log.on != on {
        if log.on.is_empty() {
            log.line(format!("modules on: {}", on.join(", ")));
        } else {
            let added: Vec<_> = on.iter().filter(|m| !log.on.contains(m)).copied().collect();
            let removed: Vec<_> = log.on.iter().filter(|m| !on.contains(m)).copied().collect();
            log.line(format!(
                "modules switched on: [{}], off: [{}]",
                added.join(", "),
                removed.join(", ")
            ));
        }
        log.on = on;
    }
    if log.active != active {
        let list = if active.is_empty() {
            "nothing".to_string()
        } else {
            active.join(", ")
        };
        log.line(format!("modules at work: {list}"));
        log.active = active;
    }

    if !dead {
        let mut text = state;
        if !my_cells.is_empty() {
            let _ = write!(text, " in {my_cells}");
        }
        if let Some((_, look)) = view {
            let _ = write!(text, " sent look {:.1}/{:.1}", look.yaw, look.pitch);
        }
        let _ = write!(text, " | {supplies}");
        log.push(
            Kind::State {
                offhand_totem: hotbar[9] == "totem_of_undying",
                totems,
            },
            text,
        );
        for (p, cells) in players.iter().zip(&their_cells) {
            let mut text = format!(
                "target #{} {:.2} blocks away at {} {}",
                p.id,
                distance(me, p.pos),
                point(p.pos),
                p.text
            );
            if let Some(k) = log.known.get(&p.id) {
                let speed = (k.step[0] * k.step[0] + k.step[2] * k.step[2]).sqrt() * 20.0;
                let _ = write!(
                    text,
                    " speed {speed:.1}/s {}",
                    if k.on_ground { "on ground" } else { "in air" }
                );
            }
            if !cells.is_empty() {
                let _ = write!(text, " in {cells}");
            }
            log.line(text);
        }
    }

    let oldest = epoch_ms().saturating_sub(window);
    while log.entries.front().is_some_and(|e| e.ms < oldest) {
        log.entries.pop_front();
    }

    if let Some((at, _)) = &log.dying
        && now - at >= SETTLE
    {
        let message = log.dying.take().and_then(|(_, message)| message);
        log.reported = true;
        let entries = std::mem::take(&mut log.entries);
        log.on.clear();
        drop(guard);
        save(&entries, &End::Died(message));
    }
}

fn inside(w: &World, feet: [f64; 3]) -> String {
    let mut found: Vec<&'static str> = Vec::new();
    for up in [0.0, 1.0] {
        let at = BlockPos::new(
            feet[0].floor() as i32,
            (feet[1] + up).floor() as i32,
            feet[2].floor() as i32,
        );
        let Some(state) = w.get_block_state(at) else {
            continue;
        };
        let name = short(state.as_block_kind().to_str());
        if !name.ends_with("air") && !found.contains(&name) {
            found.push(name);
        }
    }
    found.join(" and ")
}

enum End {
    Died(Option<String>),
    Left,
    Off,
}

fn path() -> String {
    store()
        .text(setting::PATH)
        .trim()
        .replace(TIME_TOKEN, &unix_time().as_secs().to_string())
}

fn save(entries: &VecDeque<Entry>, end: &End) {
    let (path, text) = (path(), report(entries, end));
    let spawned = std::thread::Builder::new()
        .name("fight-log".to_string())
        .spawn(move || write_file(&path, &text));
    if let Err(e) = spawned {
        crate::log_warn!("fightlog", "could not start the writer: {e}");
    }
}

fn write_file(path: &str, text: &str) {
    let written = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut f| f.write_all(text.as_bytes()));
    match written {
        Ok(()) => crate::log_info!("fightlog", "saved {path}"),
        Err(e) => crate::log_warn!("fightlog", "could not write {path}: {e}"),
    }
}

fn report(entries: &VecDeque<Entry>, end: &End) -> String {
    let mut out = String::new();
    let last = entries.back().map_or(0, |e| e.ms);
    let first = entries.front().map_or(0, |e| e.ms);
    let _ = writeln!(
        out,
        "FightLog, unix time {}, {:.1} seconds",
        unix_time().as_secs(),
        (last - first) as f64 / 1000.0
    );
    let _ = match end {
        End::Died(Some(message)) => writeln!(out, "Died: {message}"),
        End::Died(None) => writeln!(out, "Died, with no message from the server"),
        End::Left => writeln!(out, "Disconnected"),
        End::Off => writeln!(out, "FightLog was switched off"),
    };
    summary(&mut out, entries);

    out.push_str("\n== Settings of the modules that are on ==\n");
    for m in modules().filter(|m| store().enabled(m.id)) {
        let _ = write!(out, "{}:", m.name);
        for (slot, def) in m.slots().zip(m.settings()) {
            let value = match (store().value(slot), def.kind) {
                (Some(Value::Bool(on)), _) => String::from(if on { "on" } else { "off" }),
                (Some(Value::Num(n)), _) => format!("{n}"),
                (Some(Value::Range(low, high)), _) => format!("{low}-{high}"),
                (Some(Value::Choice(i)), SettingKind::Enum { options, .. }) => {
                    options.get(i as usize).copied().unwrap_or("?").to_string()
                }
                _ => continue,
            };
            let _ = write!(out, " {}={value};", def.name);
        }
        out.push('\n');
    }

    out.push_str("\n== Log, seconds before the end ==\n");
    for e in entries {
        let _ = writeln!(out, "{:>8.2} {}", -((last - e.ms) as f64) / 1000.0, e.text);
    }
    out.push('\n');
    out
}

fn summary(out: &mut String, entries: &VecDeque<Entry>) {
    out.push_str("\n== Summary ==\n");

    let mut hurt: BTreeMap<&str, (u32, f32)> = BTreeMap::new();
    let mut placed: BTreeMap<&str, [u32; 3]> = BTreeMap::new();
    let mut reasons: HashMap<&str, i64> = HashMap::new();
    let mut saying: HashMap<&str, (&str, i64)> = HashMap::new();
    let mut blasts: Vec<u64> = Vec::new();
    let [mut attacks, mut our_hits, mut our_pops, mut their_pops] = [0u32; 4];
    let [mut deaths, mut clicks, mut carts, mut setbacks] = [0u32; 4];
    let end = entries.back().map_or(0, |e| e.tick);
    for e in entries {
        match &e.kind {
            Kind::Line | Kind::State { .. } => {}
            Kind::Reason { module } => {
                if let Some((text, since)) =
                    saying.insert(module.as_str(), (e.text.as_str(), e.tick))
                {
                    *reasons.entry(text).or_default() += (e.tick - since).min(REASON_TICKS);
                }
            }
            Kind::Hurt { amount, source } => {
                let h = hurt.entry(source.as_str()).or_default();
                h.0 += 1;
                h.1 += amount;
            }
            Kind::OtherHurt { ours, .. } => our_hits += u32::from(*ours),
            Kind::Attack => attacks += 1,
            Kind::Pop { ours: true } => our_pops += 1,
            Kind::Pop { ours: false } => their_pops += 1,
            Kind::OtherDeath => deaths += 1,
            Kind::Placed { item, shown } => {
                let p = placed.entry(*item).or_default();
                p[0] += 1;
                p[1] += u32::from(*shown);
            }
            Kind::Unanswered { item } => placed.entry(*item).or_default()[2] += 1,
            Kind::CartClick => clicks += 1,
            Kind::CartSeen => carts += 1,
            Kind::CartBlast => blasts.push(e.ms),
            Kind::Setback => setbacks += 1,
        }
    }
    for (text, since) in saying.into_values() {
        *reasons.entry(text).or_default() += (end - since).min(REASON_TICKS);
    }

    let mut states = entries.iter().rev().filter_map(|e| match e.kind {
        Kind::State {
            offhand_totem,
            totems,
        } => Some((offhand_totem, totems)),
        _ => None,
    });
    if let Some((offhand, totems)) = states.next() {
        let _ = if offhand {
            writeln!(out, "Totems at the end: {totems}, one in the offhand")
        } else {
            let ticks = 1 + states.take_while(|(offhand, _)| !offhand).count();
            writeln!(
                out,
                "Totems at the end: {totems}, none in the offhand for the last {ticks} ticks"
            )
        };
    }
    let _ = writeln!(
        out,
        "Totems popped: {our_pops} mine, {their_pops} others'. Others who died: {deaths}"
    );
    let _ = writeln!(
        out,
        "Attacks sent: {attacks}. Hits on others the server puts down to me: {our_hits}"
    );
    let _ = writeln!(out, "Times the server moved me: {setbacks}");

    out.push_str("Health lost, by source (absorption not counted):\n");
    let mut hurt: Vec<_> = hurt.into_iter().collect();
    hurt.sort_by(|a, b| b.1.1.total_cmp(&a.1.1));
    for (source, (times, amount)) in hurt {
        let _ = writeln!(out, "  {amount:.1} in {times} hits: {source}");
    }

    let hit = blasts
        .iter()
        .filter(|at| {
            entries.iter().any(|e| {
                matches!(
                    e.kind,
                    Kind::OtherHurt {
                        explosion: true,
                        ..
                    }
                ) && e.ms.abs_diff(**at) <= SAME_BLAST_MS
            })
        })
        .count();
    let _ = writeln!(
        out,
        "TNT minecarts: {clicks} clicked, {carts} appeared, {} exploded, {hit} of those with someone else hurt",
        blasts.len()
    );
    out.push_str(
        "Items used on blocks (the server shows it there only for items that become a block):\n",
    );
    for (item, [answered, shown, lost]) in placed {
        let item = if item.is_empty() { "empty hand" } else { item };
        let _ = writeln!(
            out,
            "  {item}: {answered} answered, {shown} shown placed, {lost} never answered"
        );
    }

    out.push_str(
        "What the modules were saying, in ticks (modules overlap, a line counts for 45 at most):\n",
    );
    let mut reasons: Vec<_> = reasons.into_iter().collect();
    reasons.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    for (text, ticks) in reasons {
        let _ = writeln!(out, "  {ticks:>5}  {text}");
    }
}
