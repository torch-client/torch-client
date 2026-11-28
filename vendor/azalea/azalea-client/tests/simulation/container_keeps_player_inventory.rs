use azalea_chat::FormattedText;
use azalea_client::test_utils::prelude::*;
use azalea_core::position::ChunkPos;
use azalea_entity::inventory::Inventory;
use azalea_inventory::ItemStack;
use azalea_protocol::packets::{
    ConnectionProtocol,
    game::{
        ClientboundContainerClose, ClientboundContainerSetContent, ClientboundContainerSetSlot,
        ClientboundOpenScreen, ClientboundSetChunkCacheCenter,
    },
};
use azalea_registry::builtin::{ItemKind, MenuKind};

const HOTBAR: usize = 36;
const MAIN: usize = 9;

fn held(simulation: &mut Simulation, slot: usize) -> ItemKind {
    let mut kind = ItemKind::Air;
    simulation.with_component(|inventory: &Inventory| {
        kind = inventory.inventory_menu.slot(slot).unwrap().kind();
    });
    kind
}

fn open(simulation: &mut Simulation, container_id: i32, menu_type: MenuKind) {
    simulation.receive_packet(ClientboundOpenScreen {
        container_id,
        menu_type,
        title: FormattedText::default(),
    });
    simulation.tick();
}

#[test]
fn test_container_keeps_player_inventory() {
    let _lock = init();

    let mut simulation = Simulation::new(ConnectionProtocol::Game);
    simulation.receive_packet(default_login_packet());
    simulation.tick();
    simulation.receive_packet(ClientboundSetChunkCacheCenter { x: 1, z: 23 });
    simulation.receive_packet(make_basic_empty_chunk(
        ChunkPos::new(1, 23),
        (384 + 64) / 16,
    ));
    simulation.tick();

    simulation.receive_packet(ClientboundContainerSetSlot {
        container_id: 0,
        state_id: 1,
        slot: HOTBAR as u16,
        item_stack: ItemKind::DiamondPickaxe.into(),
    });
    simulation.tick();

    open(&mut simulation, 1, MenuKind::Lectern);
    simulation.receive_packet(ClientboundContainerSetContent {
        container_id: 1,
        state_id: 1,
        items: vec![ItemKind::WrittenBook.into()],
        carried_item: ItemStack::Empty,
    });
    simulation.tick();
    assert_eq!(held(&mut simulation, HOTBAR), ItemKind::DiamondPickaxe);

    simulation.receive_packet(ClientboundContainerSetSlot {
        container_id: 0,
        state_id: 2,
        slot: MAIN as u16,
        item_stack: ItemKind::Stick.into(),
    });
    simulation.tick();
    assert_eq!(held(&mut simulation, MAIN), ItemKind::Stick);
    simulation.with_component(|inventory: &Inventory| {
        assert_eq!(inventory.state_id, 2);
        assert_eq!(inventory.container_state_id, 1);
    });

    simulation.receive_packet(ClientboundContainerClose { container_id: 1 });
    simulation.tick();
    assert_eq!(held(&mut simulation, HOTBAR), ItemKind::DiamondPickaxe);
    assert_eq!(held(&mut simulation, MAIN), ItemKind::Stick);

    open(&mut simulation, 2, MenuKind::Generic9x3);
    open(&mut simulation, 3, MenuKind::Generic9x6);
    simulation.receive_packet(ClientboundContainerClose { container_id: 3 });
    simulation.tick();
    assert_eq!(held(&mut simulation, HOTBAR), ItemKind::DiamondPickaxe);
    assert_eq!(held(&mut simulation, MAIN), ItemKind::Stick);
}
