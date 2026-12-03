use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use azalea::Client;
use azalea_protocol::packets::game::s_container_close::ServerboundContainerClose;

use super::registry::Id;
use super::{Edge, Phase, store};

static EDGE: Edge = Edge::new(Id::XCarry);

static HELD: AtomicBool = AtomicBool::new(false);

pub fn hold_close() -> bool {
    let hold = store().enabled(Id::XCarry);
    if hold {
        HELD.store(true, Relaxed);
    }
    hold
}

pub fn tick(bot: &Client) {
    if let Phase::Stopped = EDGE.poll(store())
        && HELD.swap(false, Relaxed)
    {
        bot.write_packet(ServerboundContainerClose { container_id: 0 });
    }
}
