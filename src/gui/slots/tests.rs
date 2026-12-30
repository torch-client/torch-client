use super::*;

fn stack(item: &'static str, count: u8) -> SlotStack {
    SlotStack {
        item,
        count,
        ..Default::default()
    }
}

fn snap(gamemode: Gamemode, filled: &[(usize, SlotStack)]) -> Snapshot {
    let mut menu_slots = vec![SlotStack::default(); MENU_SLOTS];
    for (i, s) in filled {
        menu_slots[*i] = s.clone();
    }
    Snapshot {
        menu_slots: menu_slots.into(),
        gamemode,
        ..Default::default()
    }
}

fn describe(a: &InvAction) -> String {
    match a {
        InvAction::Click(op) => match op {
            ClickOperation::Pickup(PickupClick::Left { slot: Some(s) }) => {
                format!("pickup_left({s})")
            }
            ClickOperation::Pickup(PickupClick::Right { slot: Some(s) }) => {
                format!("pickup_right({s})")
            }
            ClickOperation::Pickup(PickupClick::Left { slot: None }) => "pickup_left(-999)".into(),
            ClickOperation::Pickup(PickupClick::Right { slot: None }) => {
                "pickup_right(-999)".into()
            }
            ClickOperation::Pickup(PickupClick::LeftOutside) => "drop_all".into(),
            ClickOperation::Pickup(PickupClick::RightOutside) => "drop_one".into(),
            ClickOperation::QuickMove(QuickMoveClick::Left { slot }) => {
                format!("quick_move_left({slot})")
            }
            ClickOperation::QuickMove(QuickMoveClick::Right { slot }) => {
                format!("quick_move_right({slot})")
            }
            ClickOperation::Swap(s) => format!("swap({},{})", s.source_slot, s.target_slot),
            ClickOperation::Clone(c) => format!("clone({})", c.slot),
            ClickOperation::Throw(ThrowClick::Single { slot }) => format!("throw_one({slot})"),
            ClickOperation::Throw(ThrowClick::All { slot }) => format!("throw_all({slot})"),
            ClickOperation::PickupAll(c) => format!("pickup_all({})", c.slot),
            ClickOperation::QuickCraft(q) => {
                let kind = match q.kind {
                    QuickCraftKind::Left => "l",
                    QuickCraftKind::Right => "r",
                    QuickCraftKind::Middle => "m",
                };
                let stage = match q.status {
                    QuickCraftStatus::Start => "start".to_string(),
                    QuickCraftStatus::Add { slot } => format!("add{slot}"),
                    QuickCraftStatus::End => "end".to_string(),
                };
                format!("drag_{kind}_{stage}")
            }
        },
        InvAction::CreativeSet { slot, stack } => {
            if stack.is_empty() {
                format!("set({slot},empty)")
            } else {
                format!("set({slot},{}x{})", stack.item, stack.count)
            }
        }
        InvAction::CreativeDrop { stack } => {
            format!("creative_drop({}x{})", stack.item, stack.count)
        }
        InvAction::Close => "close".into(),
        InvAction::CloseWindow(id) => format!("close_window({id})"),
        InvAction::ForgetWindow(id) => format!("forget_window({id})"),
        InvAction::SlotStateChanged { slot, enabled } => {
            format!("slot_state({slot},{enabled})")
        }
        InvAction::CreativeBundleClick {
            slot,
            right,
            cursor,
        } => {
            format!(
                "creative_bundle_click({slot},{right},{}x{})",
                cursor.item, cursor.count
            )
        }
        InvAction::BundleSelect {
            slot,
            wire_slot,
            step,
        } => {
            format!("bundle_select({slot},{wire_slot},{step})")
        }
        InvAction::ButtonClick(_)
        | InvAction::SelectTrade(_)
        | InvAction::SetBeacon { .. }
        | InvAction::RenameItem(_)
        | InvAction::RunCommand(_)
        | InvAction::SaveHotbar(_)
        | InvAction::LoadHotbar(_)
        | InvAction::ShowSavedHotbars => "other".into(),
        #[cfg(feature = "click_gui")]
        InvAction::ItemEdit(_) => "other".into(),
    }
}

fn run(
    gamemode: Gamemode,
    slots: &[(usize, SlotStack)],
    cursor: SlotStack,
    slot: usize,
    input: GuiInput,
) -> (Vec<String>, SlotStack) {
    let snap = snap(gamemode, slots);
    let mut out = Vec::new();
    let mode = Layout::PlayerMenu.mode(gamemode);
    let (after, _preview) = slot_clicks(
        &input,
        mode,
        Layout::PlayerMenu,
        slot,
        &snap,
        &cursor,
        &mut out,
    );
    (out.iter().map(describe).collect(), after)
}

fn left() -> GuiInput {
    GuiInput {
        left_click: true,
        ..Default::default()
    }
}
fn right() -> GuiInput {
    GuiInput {
        right_click: true,
        ..Default::default()
    }
}

#[test]
fn survival_clicks_map_to_container_operations() {
    let filled = [(9, stack("stone", 20))];
    let cases: Vec<(GuiInput, &str)> = vec![
        (left(), "pickup_left(9)"),
        (right(), "pickup_right(9)"),
        (
            GuiInput {
                shift: true,
                ..left()
            },
            "quick_move_left(9)",
        ),
        (
            GuiInput {
                shift: true,
                ..right()
            },
            "quick_move_right(9)",
        ),
    ];
    for (input, want) in cases {
        let (acts, _) = run(Gamemode::Survival, &filled, SlotStack::default(), 9, input);
        assert_eq!(acts, vec![want.to_string()]);
    }
}

#[test]
fn survival_hotbar_key_swaps_and_needs_a_free_cursor() {
    let mut input = GuiInput::default();
    input.hotbar_keys[2] = true;
    let filled = [(9, stack("stone", 20))];
    let (acts, _) = run(Gamemode::Survival, &filled, SlotStack::default(), 9, input);
    assert_eq!(acts, vec!["swap(9,2)".to_string()]);

    let mut input = GuiInput::default();
    input.hotbar_keys[2] = true;
    let (acts, _) = run(Gamemode::Survival, &filled, stack("dirt", 1), 9, input);
    assert!(acts.is_empty());
}

#[test]
fn survival_throw_needs_an_item_and_a_free_cursor() {
    let filled = [(9, stack("stone", 20))];
    let q = GuiInput {
        drop_key: true,
        ..Default::default()
    };
    let (acts, _) = run(Gamemode::Survival, &filled, SlotStack::default(), 9, q);
    assert_eq!(acts, vec!["throw_one(9)".to_string()]);

    let ctrl_q = GuiInput {
        drop_key: true,
        ctrl: true,
        ..Default::default()
    };
    let (acts, _) = run(Gamemode::Survival, &filled, SlotStack::default(), 9, ctrl_q);
    assert_eq!(acts, vec!["throw_all(9)".to_string()]);

    let q = GuiInput {
        drop_key: true,
        ..Default::default()
    };
    let (acts, _) = run(Gamemode::Survival, &[], SlotStack::default(), 9, q);
    assert!(acts.is_empty());
    let q = GuiInput {
        drop_key: true,
        ..Default::default()
    };
    let (acts, _) = run(Gamemode::Survival, &filled, stack("dirt", 1), 9, q);
    assert!(acts.is_empty());
}

#[test]
fn middle_click_clones_only_in_creative() {
    let filled = [(9, stack("stone", 20))];
    let mid = GuiInput {
        middle_click: true,
        ..Default::default()
    };
    let (acts, _) = run(Gamemode::Survival, &filled, SlotStack::default(), 9, mid);
    assert!(acts.is_empty(), "survival has no pick-block in a container");

    let mid = GuiInput {
        middle_click: true,
        ..Default::default()
    };
    let (acts, cursor) = run(Gamemode::Creative, &filled, SlotStack::default(), 9, mid);
    assert!(acts.is_empty());
    assert_eq!((cursor.item, cursor.count), ("stone", 64));
}

#[test]
fn outside_click_drops_the_cursor() {
    let mut out = Vec::new();
    let mut cursor = stack("stone", 5);
    emit_outside_click(Mode::Protocol, false, &mut cursor, &mut out);
    assert_eq!(
        out.iter().map(describe).collect::<Vec<_>>(),
        vec!["drop_all"]
    );

    let mut out = Vec::new();
    let mut cursor = stack("stone", 5);
    emit_outside_click(Mode::Protocol, true, &mut cursor, &mut out);
    assert_eq!(
        out.iter().map(describe).collect::<Vec<_>>(),
        vec!["drop_one"]
    );

    let mut out = Vec::new();
    let mut cursor = stack("stone", 5);
    emit_outside_click(Mode::Local, true, &mut cursor, &mut out);
    assert_eq!(
        out.iter().map(describe).collect::<Vec<_>>(),
        vec!["creative_drop(stonex1)"]
    );
    assert_eq!(cursor.count, 4);
    emit_outside_click(Mode::Local, false, &mut cursor, &mut out);
    assert!(cursor.is_empty());
}

#[test]
fn creative_left_click_places_the_whole_stack() {
    let mut menu = MenuModel::from_snapshot(&snap(Gamemode::Creative, &[]), stack("stone", 32));
    menu.pickup(9, false);
    assert_eq!(menu.slots[9].count, 32);
    assert!(menu.cursor.is_empty());
}

#[test]
fn creative_left_click_merges_up_to_the_max_stack() {
    let filled = [(9, stack("stone", 50))];
    let mut menu = MenuModel::from_snapshot(&snap(Gamemode::Creative, &filled), stack("stone", 32));
    menu.pickup(9, false);
    assert_eq!(menu.slots[9].count, 64);
    assert_eq!(menu.cursor.count, 18);
}

#[test]
fn creative_left_click_swaps_a_different_item() {
    let filled = [(9, stack("dirt", 10))];
    let mut menu = MenuModel::from_snapshot(&snap(Gamemode::Creative, &filled), stack("stone", 32));
    menu.pickup(9, false);
    assert_eq!(menu.slots[9].count, 32);
    assert_eq!((menu.cursor.item, menu.cursor.count), ("dirt", 10));
}

#[test]
fn creative_left_click_takes_the_whole_slot() {
    let filled = [(9, stack("stone", 40))];
    let (acts, cursor) = run(Gamemode::Creative, &filled, SlotStack::default(), 9, left());
    assert_eq!(acts, vec!["set(9,empty)".to_string()]);
    assert_eq!(cursor.count, 40);
}

#[test]
fn creative_right_click_places_one_and_takes_half() {
    let mut menu = MenuModel::from_snapshot(&snap(Gamemode::Creative, &[]), stack("stone", 32));
    menu.pickup(9, true);
    assert_eq!(menu.slots[9].count, 1);
    assert_eq!(menu.cursor.count, 31);

    let filled = [(9, stack("stone", 10))];
    let mut menu = MenuModel::from_snapshot(&snap(Gamemode::Creative, &filled), stack("stone", 32));
    menu.pickup(9, true);
    assert_eq!(menu.slots[9].count, 11);
    assert_eq!(menu.cursor.count, 31);

    let filled = [(9, stack("stone", 9))];
    let (acts, cursor) = run(
        Gamemode::Creative,
        &filled,
        SlotStack::default(),
        9,
        right(),
    );
    assert_eq!(acts, vec!["set(9,stonex4)".to_string()]);
    assert_eq!(cursor.count, 5);
}

#[test]
fn creative_shift_click_moves_between_rows() {
    let filled = [(9, stack("stone", 40))];
    let shift = GuiInput {
        shift: true,
        ..left()
    };
    let (acts, cursor) = run(Gamemode::Creative, &filled, SlotStack::default(), 9, shift);
    assert_eq!(
        acts,
        vec!["set(9,empty)".to_string(), "set(36,stonex40)".to_string()]
    );
    assert!(cursor.is_empty());

    let filled = [(36, stack("stone", 40)), (10, stack("stone", 30))];
    let shift = GuiInput {
        shift: true,
        ..left()
    };
    let (acts, _) = run(Gamemode::Creative, &filled, SlotStack::default(), 36, shift);
    assert_eq!(
        acts,
        vec![
            "set(9,stonex6)".to_string(),
            "set(10,stonex64)".to_string(),
            "set(36,empty)".to_string(),
        ]
    );
}

#[test]
fn creative_hotbar_key_swaps_two_slots() {
    let filled = [(9, stack("stone", 40)), (38, stack("dirt", 5))];
    let mut input = GuiInput::default();
    input.hotbar_keys[2] = true;
    let (acts, _) = run(Gamemode::Creative, &filled, SlotStack::default(), 9, input);
    assert_eq!(
        acts,
        vec!["set(9,dirtx5)".to_string(), "set(38,stonex40)".to_string()]
    );
}

#[test]
fn creative_throw_empties_by_one_or_by_stack() {
    let filled = [(9, stack("stone", 40))];
    let q = GuiInput {
        drop_key: true,
        ..Default::default()
    };
    let (acts, _) = run(Gamemode::Creative, &filled, SlotStack::default(), 9, q);
    assert_eq!(
        acts,
        vec![
            "creative_drop(stonex1)".to_string(),
            "set(9,stonex39)".to_string()
        ]
    );

    let ctrl_q = GuiInput {
        drop_key: true,
        ctrl: true,
        ..Default::default()
    };
    let (acts, _) = run(Gamemode::Creative, &filled, SlotStack::default(), 9, ctrl_q);
    assert_eq!(
        acts,
        vec![
            "creative_drop(stonex40)".to_string(),
            "set(9,empty)".to_string()
        ]
    );
}

#[test]
fn creative_never_sets_the_craft_result_slot() {
    let filled = [(0, stack("stone", 3))];
    let (acts, cursor) = run(Gamemode::Creative, &filled, SlotStack::default(), 0, left());
    assert!(acts.is_empty(), "unexpected {acts:?}");
    assert_eq!(cursor.count, 3);
}

#[test]
fn armor_slots_take_only_their_own_piece_and_only_one() {
    let mut menu = MenuModel::from_snapshot(&snap(Gamemode::Creative, &[]), stack("stone", 8));
    menu.pickup(5, false);
    assert!(menu.slots[5].is_empty(), "the helmet slot refuses a block");
    assert_eq!(menu.cursor.count, 8, "and the cursor keeps the whole stack");

    let mut menu =
        MenuModel::from_snapshot(&snap(Gamemode::Creative, &[]), stack("diamond_helmet", 3));
    menu.pickup(5, false);
    assert_eq!(menu.slots[5].count, 1);
    assert_eq!(menu.cursor.count, 2);
}

#[test]
fn shulker_box_and_dispenser_layouts() {
    let shulker = Layout::ShulkerBox;
    assert_eq!(shulker.size(), (176.0, 167.0));
    assert_eq!(shulker.slot_count(), 63);
    assert_eq!(shulker.slot_pos(0), (8.0, 18.0));
    assert_eq!(shulker.slot_pos(26), (152.0, 54.0));
    assert_eq!(shulker.slot_pos(27), (8.0, 84.0));
    assert_eq!(shulker.slot_pos(62), (152.0, 142.0));
    assert!(shulker.may_place(4, "stone"));
    assert!(!shulker.may_place(4, "shulker_box"));
    assert!(!shulker.may_place(4, "red_shulker_box"));
    assert!(
        shulker.may_place(30, "red_shulker_box"),
        "player rows take anything"
    );

    let dispenser = Layout::Dispenser;
    assert_eq!(dispenser.size(), (176.0, 166.0));
    assert_eq!(dispenser.slot_count(), 45);
    assert_eq!(dispenser.slot_pos(0), (62.0, 17.0));
    assert_eq!(dispenser.slot_pos(4), (80.0, 35.0));
    assert_eq!(dispenser.slot_pos(8), (98.0, 53.0));
    assert_eq!(dispenser.slot_pos(9), (8.0, 84.0));
    assert!(dispenser.may_place(0, "red_shulker_box"));
}

#[test]
fn crafter_layout_and_slot_toggles() {
    let crafter = Layout::Crafter(0b10);
    assert_eq!(crafter.size(), (176.0, 166.0));
    assert_eq!(crafter.slot_count(), 46);
    assert_eq!(crafter.slot_pos(0), (26.0, 17.0));
    assert_eq!(crafter.slot_pos(8), (62.0, 53.0));
    assert_eq!(crafter.slot_pos(9), (8.0, 84.0));
    assert_eq!(crafter.slot_pos(44), (152.0, 142.0));
    assert_eq!(crafter.slot_pos(45), (134.0, 35.0));
    assert!(crafter.may_place(0, "stone"));
    assert!(!crafter.may_place(1, "stone"), "disabled slot");
    assert!(crafter.may_place(10, "stone"));
    assert!(!crafter.may_place(45, "stone"), "result slot");
    assert!(!crafter.may_pickup(45));
    assert!(crafter.may_pickup(0));

    let survival = snap(Gamemode::Survival, &[(2, stack("stone", 1))]);
    let click = |snap: &Snapshot, input: GuiInput, slot: usize| {
        let mut out = Vec::new();
        slot_clicks(
            &input,
            Mode::Protocol,
            crafter,
            slot,
            snap,
            &SlotStack::default(),
            &mut out,
        );
        out.iter().map(describe).collect::<Vec<_>>()
    };
    assert_eq!(
        click(&survival, left(), 0),
        ["slot_state(0,false)", "pickup_left(0)"]
    );
    assert_eq!(
        click(&survival, right(), 1),
        ["slot_state(1,true)", "pickup_right(1)"]
    );
    assert_eq!(
        click(&survival, left(), 2),
        ["pickup_left(2)"],
        "occupied slot"
    );
    assert_eq!(
        click(&survival, left(), 10),
        ["pickup_left(10)"],
        "player row"
    );
    let spectator = snap(Gamemode::Spectator, &[]);
    assert_eq!(click(&spectator, left(), 0), ["pickup_left(0)"]);

    let mut key = GuiInput::default();
    key.hotbar_keys[3] = true;
    assert_eq!(click(&survival, key.clone(), 0), ["swap(0,3)"]);
    assert_eq!(click(&survival, key.clone(), 1), ["swap(1,3)"]);
    let mut hotbar = vec![SlotStack::default(); 10];
    hotbar[3] = stack("stone", 4);
    let holding = Snapshot {
        hotbar: hotbar.into(),
        ..snap(Gamemode::Survival, &[])
    };
    assert_eq!(click(&holding, key, 1), ["slot_state(1,true)", "swap(1,3)"]);

    let mut state = SlotState::default();
    let mut out = Vec::new();
    let after = apply_one(
        Mode::Protocol,
        crafter,
        SlotClick::Pickup { right: false },
        1,
        &survival,
        &stack("stone", 5),
        &mut state,
        &mut out,
    );
    let out: Vec<_> = out.iter().map(describe).collect();
    assert_eq!(out, ["slot_state(1,true)", "pickup_left(1)"]);
    assert!(after.is_empty());
}

#[test]
fn the_craft_result_slot_never_accepts_a_stack() {
    for layout in [Layout::PlayerMenu, Layout::Crafting] {
        assert!(!layout.may_place(0, "stone"), "{layout:?} result slot");
    }
    let mut menu = MenuModel::from_snapshot(&snap(Gamemode::Creative, &[]), stack("stone", 8));
    menu.pickup(0, false);
    assert!(menu.slots[0].is_empty());
    assert_eq!(
        menu.cursor.count, 8,
        "the stack is still in hand, not destroyed"
    );
}

#[test]
fn a_full_matching_slot_is_not_a_drag_target() {
    let full = slot_capacity(Layout::PlayerMenu, 9, "stone");
    let snapshot = snap(Gamemode::Creative, &[(9, stack("stone", full))]);
    let carried = stack("stone", 6);
    let mut menu = MenuModel::from_snapshot(&snapshot, carried);
    menu.quick_craft(DragKind::Left, &[10, 11]);
    assert_eq!((menu.slots[10].count, menu.slots[11].count), (3, 3));
    assert!(menu.cursor.is_empty());
}

#[test]
fn quick_move_equips_armor() {
    let filled = [(9, stack("diamond_helmet", 1))];
    let shift = GuiInput {
        shift: true,
        ..left()
    };
    let (acts, _) = run(Gamemode::Creative, &filled, SlotStack::default(), 9, shift);
    assert_eq!(
        acts,
        vec![
            "set(5,diamond_helmetx1)".to_string(),
            "set(9,empty)".to_string()
        ]
    );
}

#[test]
fn outside_click_drops_once_per_press() {
    let mut out = Vec::new();
    let mut cursor = stack("stone", 5);
    emit_outside_click(Mode::Local, false, &mut cursor, &mut out);
    assert_eq!(
        out.iter().map(describe).collect::<Vec<_>>(),
        vec!["creative_drop(stonex5)"]
    );
    assert!(cursor.is_empty(), "the whole stack left the cursor");

    emit_outside_click(Mode::Local, false, &mut cursor, &mut out);
    assert_eq!(out.len(), 1, "an empty cursor drops nothing");
}

#[test]
fn pickup_all_rakes_partial_stacks_first() {
    let mut menu = MenuModel::from_snapshot(
        &snap(
            Gamemode::Creative,
            &[
                (9, stack("stone", 64)),
                (10, stack("stone", 20)),
                (11, stack("stone", 5)),
            ],
        ),
        stack("stone", 30),
    );
    menu.pickup_all(20);

    assert_eq!(menu.cursor.count, 64, "the cursor fills to a full stack");
    assert!(menu.slots[10].is_empty(), "partial taken whole");
    assert!(menu.slots[11].is_empty(), "partial taken whole");
    assert_eq!(
        menu.slots[9].count,
        64 - 9,
        "the full stack covers only the shortfall"
    );
}

#[test]
fn pickup_all_needs_a_loaded_cursor_and_an_empty_slot() {
    let filled = [(9, stack("stone", 64))];
    let mut menu =
        MenuModel::from_snapshot(&snap(Gamemode::Creative, &filled), SlotStack::default());
    menu.pickup_all(20);
    assert!(menu.cursor.is_empty());
    assert_eq!(menu.slots[9].count, 64);

    let mut menu = MenuModel::from_snapshot(&snap(Gamemode::Creative, &filled), stack("stone", 1));
    menu.pickup_all(9);
    assert_eq!(menu.cursor.count, 1);
    assert_eq!(menu.slots[9].count, 64);
}

#[test]
fn pickup_all_ignores_a_different_item() {
    let filled = [(9, stack("dirt", 40))];
    let mut menu = MenuModel::from_snapshot(&snap(Gamemode::Creative, &filled), stack("stone", 3));
    menu.pickup_all(20);
    assert_eq!(menu.cursor.count, 3);
    assert_eq!(menu.slots[9].count, 40);
}

#[test]
fn left_drag_splits_evenly_and_keeps_the_remainder() {
    let mut menu = MenuModel::from_snapshot(&snap(Gamemode::Creative, &[]), stack("stone", 10));
    menu.quick_craft(DragKind::Left, &[9, 10, 11]);
    assert_eq!(
        (
            menu.slots[9].count,
            menu.slots[10].count,
            menu.slots[11].count
        ),
        (3, 3, 3)
    );
    assert_eq!(
        menu.cursor.count, 1,
        "the indivisible remainder stays on the cursor"
    );
}

#[test]
fn left_drag_fills_empty_slots() {
    let mut menu = MenuModel::from_snapshot(&snap(Gamemode::Creative, &[]), stack("stone", 4));
    menu.quick_craft(DragKind::Left, &[9, 10]);
    assert_eq!(menu.slots[9].count, 2);
    assert_eq!(menu.slots[10].count, 2);
    assert!(menu.cursor.is_empty());
}

#[test]
fn right_drag_places_one_each() {
    let mut menu = MenuModel::from_snapshot(&snap(Gamemode::Creative, &[]), stack("stone", 10));
    menu.quick_craft(DragKind::Right, &[9, 10, 11]);
    assert_eq!(
        (
            menu.slots[9].count,
            menu.slots[10].count,
            menu.slots[11].count
        ),
        (1, 1, 1)
    );
    assert_eq!(menu.cursor.count, 7);
}

#[test]
fn drag_merges_into_matching_stacks_and_skips_others() {
    let mut menu = MenuModel::from_snapshot(
        &snap(
            Gamemode::Creative,
            &[(9, stack("stone", 1)), (10, stack("dirt", 1))],
        ),
        stack("stone", 6),
    );
    menu.quick_craft(DragKind::Left, &[9, 10, 11]);
    assert_eq!(menu.slots[9].count, 3);
    assert_eq!((menu.slots[10].item, menu.slots[10].count), ("dirt", 1));
    assert_eq!(menu.slots[11].count, 2);
    assert_eq!(menu.cursor.count, 2);
}

#[test]
fn a_single_slot_drag_is_just_a_click() {
    let mut menu = MenuModel::from_snapshot(&snap(Gamemode::Creative, &[]), stack("stone", 8));
    menu.quick_craft(DragKind::Left, &[9]);
    assert_eq!(menu.slots[9].count, 8);
    assert!(menu.cursor.is_empty());

    let mut menu = MenuModel::from_snapshot(&snap(Gamemode::Creative, &[]), stack("stone", 8));
    menu.quick_craft(DragKind::Right, &[9]);
    assert_eq!(menu.slots[9].count, 1);
    assert_eq!(menu.cursor.count, 7);
}

#[test]
fn middle_drag_fills_every_slot_to_a_full_stack() {
    let mut menu = MenuModel::from_snapshot(&snap(Gamemode::Creative, &[]), stack("stone", 2));
    menu.quick_craft(DragKind::Middle, &[9, 10]);
    assert_eq!(menu.slots[9].count, 64);
    assert_eq!(menu.slots[10].count, 64);
}

#[test]
fn a_press_with_an_empty_cursor_is_a_pickup_not_a_drag() {
    let clicks = resolve_slot_clicks(&left(), true, false, true);
    assert_eq!(clicks, vec![SlotClick::Pickup { right: false }]);
    let clicks = resolve_slot_clicks(&left(), false, false, true);
    assert!(clicks.is_empty(), "unexpected {clicks:?}");
}

#[test]
fn a_protocol_drag_sends_the_three_stage_sequence() {
    let mut out = Vec::new();
    let mut menu = MenuModel::from_snapshot(&snap(Gamemode::Survival, &[]), stack("stone", 6));
    let _ = &mut menu;
    for status in [
        QuickCraftStatus::Start,
        QuickCraftStatus::Add { slot: 9 },
        QuickCraftStatus::Add { slot: 10 },
        QuickCraftStatus::End,
    ] {
        out.push(InvAction::Click(ClickOperation::QuickCraft(
            QuickCraftClick {
                kind: QuickCraftKind::Left,
                status,
            },
        )));
    }
    assert_eq!(
        out.iter().map(describe).collect::<Vec<_>>(),
        vec!["drag_l_start", "drag_l_add9", "drag_l_add10", "drag_l_end"]
    );
}

fn dragging(kind: DragKind, slots: &[usize]) -> Drag {
    Drag {
        kind: Some(kind),
        slots: slots.to_vec(),
        double: false,
        remainder: None,
        ..Default::default()
    }
}

#[test]
fn drag_preview_shows_the_share_and_shrinks_the_cursor() {
    let snapshot = snap(Gamemode::Survival, &[]);
    let carried = stack("stone", 9);
    let mut drag = dragging(DragKind::Left, &[9, 10, 11]);
    drag.recalculate_remainder(Layout::PlayerMenu, &snapshot, &carried);

    for slot in [9, 10, 11] {
        let (preview, capped) = drag
            .slot_preview(Layout::PlayerMenu, slot, &snapshot, &carried)
            .unwrap();
        assert_eq!(preview.count, 3, "an even split of 9 over three slots");
        assert!(!capped);
    }
    assert_eq!(drag.remainder, Some(0));
    assert!(
        drag.slot_preview(Layout::PlayerMenu, 12, &snapshot, &carried)
            .is_none()
    );
}

#[test]
fn drag_over_a_slot_above_its_capacity_takes_nothing() {
    let snapshot = snap(Gamemode::Survival, &[(5, stack("stone", 64))]);
    let carried = stack("stone", 8);
    let mut drag = dragging(DragKind::Left, &[5, 9]);
    drag.recalculate_remainder(Layout::PlayerMenu, &snapshot, &carried);

    assert_eq!(drag.remainder, Some(4));
}

#[test]
fn drag_over_only_an_over_capacity_slot_keeps_the_whole_stack() {
    let snapshot = snap(Gamemode::Survival, &[(5, stack("stone", 3))]);
    let carried = stack("stone", 6);
    let mut drag = dragging(DragKind::Left, &[5]);
    drag.recalculate_remainder(Layout::PlayerMenu, &snapshot, &carried);

    assert_eq!(drag.remainder, Some(6));
}

#[test]
fn drag_preview_merges_onto_what_a_slot_already_holds() {
    let snapshot = snap(Gamemode::Survival, &[(9, stack("stone", 2))]);
    let carried = stack("stone", 4);
    let mut drag = dragging(DragKind::Left, &[9, 10]);
    drag.recalculate_remainder(Layout::PlayerMenu, &snapshot, &carried);

    let (preview, _) = drag
        .slot_preview(Layout::PlayerMenu, 9, &snapshot, &carried)
        .unwrap();
    assert_eq!(preview.count, 4, "2 already there plus a share of 2");
    let (preview, _) = drag
        .slot_preview(Layout::PlayerMenu, 10, &snapshot, &carried)
        .unwrap();
    assert_eq!(preview.count, 2);
    assert_eq!(drag.remainder, Some(0));
}

#[test]
fn drag_preview_flags_a_clamped_share() {
    let snapshot = snap(Gamemode::Survival, &[]);
    let carried = stack("stone", 4);
    let mut drag = dragging(DragKind::Left, &[5, 9]);
    drag.recalculate_remainder(Layout::PlayerMenu, &snapshot, &carried);

    let (preview, capped) = drag
        .slot_preview(Layout::PlayerMenu, 5, &snapshot, &carried)
        .unwrap();
    assert_eq!(preview.count, 1, "an armour slot takes one");
    assert!(capped, "a clamped share draws its count in yellow");

    let (preview, capped) = drag
        .slot_preview(Layout::PlayerMenu, 9, &snapshot, &carried)
        .unwrap();
    assert_eq!(preview.count, 2, "an ordinary slot takes the whole share");
    assert!(!capped);

    assert_eq!(drag.remainder, Some(1));
}

#[test]
fn only_the_player_menu_caps_its_armour_slots() {
    assert_eq!(slot_capacity(Layout::PlayerMenu, 5, "stone"), 1);
    assert_eq!(slot_capacity(Layout::Chest(3), 5, "stone"), 64);
    assert_eq!(slot_capacity(Layout::Crafting, 5, "stone"), 64);
}

#[test]
fn the_preview_matches_what_the_release_places() {
    let snapshot = snap(Gamemode::Creative, &[(9, stack("stone", 2))]);
    let carried = stack("stone", 7);
    let slots = [9, 10, 11];
    let mut drag = dragging(DragKind::Left, &slots);
    drag.recalculate_remainder(Layout::PlayerMenu, &snapshot, &carried);
    let previewed: Vec<u8> = slots
        .iter()
        .map(|s| {
            drag.slot_preview(Layout::PlayerMenu, *s, &snapshot, &carried)
                .unwrap()
                .0
                .count
        })
        .collect();
    let remainder = drag.remainder.unwrap();

    let mut menu = MenuModel::from_snapshot(&snapshot, carried);
    menu.quick_craft(DragKind::Left, &slots);
    let placed: Vec<u8> = slots.iter().map(|s| menu.slots[*s].count).collect();

    assert_eq!(previewed, placed);
    assert_eq!(remainder, menu.cursor.count);
}

struct Frame {
    input: GuiInput,
    hovered: Option<usize>,
}

fn press(slot: usize) -> Frame {
    Frame {
        input: GuiInput {
            left_click: true,
            left_down: true,
            ..Default::default()
        },
        hovered: Some(slot),
    }
}
fn hold(slot: usize) -> Frame {
    Frame {
        input: GuiInput {
            left_down: true,
            ..Default::default()
        },
        hovered: Some(slot),
    }
}
fn release(slot: Option<usize>) -> Frame {
    Frame {
        input: GuiInput {
            left_release: true,
            ..Default::default()
        },
        hovered: slot,
    }
}

fn gesture(
    gamemode: Gamemode,
    filled: &[(usize, SlotStack)],
    cursor: SlotStack,
    frames: Vec<Frame>,
) -> (Vec<String>, SlotStack) {
    let snapshot = snap(gamemode, filled);
    let mut state = SlotState::default();
    let mut cursor = cursor;
    let mut out = Vec::new();
    for frame in frames {
        let ctx = ScreenCtx {
            input: &frame.input,
            vw: 400.0,
            vh: 240.0,
        };
        drag_step(
            &ctx,
            &snapshot,
            Layout::PlayerMenu,
            frame.hovered,
            &mut state,
            &mut cursor,
            &mut out,
        );
    }
    (out.iter().map(describe).collect(), cursor)
}

#[test]
fn releasing_over_a_different_item_swaps() {
    let (acts, cursor) = gesture(
        Gamemode::Creative,
        &[(9, stack("dirt", 10))],
        stack("stone", 32),
        vec![press(9), release(Some(9))],
    );
    assert_eq!(acts, vec!["set(9,stonex32)".to_string()]);
    assert_eq!((cursor.item, cursor.count), ("dirt", 10));
}

#[test]
fn a_press_and_release_in_one_frame_acts_once() {
    let snapshot = snap(Gamemode::Creative, &[]);
    let mut state = SlotState::default();
    let mut cursor = stack("stone", 8);
    let mut out = Vec::new();
    let input = GuiInput {
        left_click: true,
        left_release: true,
        ..Default::default()
    };
    let ctx = ScreenCtx {
        input: &input,
        vw: 400.0,
        vh: 240.0,
    };
    let consumed = drag_step(
        &ctx,
        &snapshot,
        Layout::PlayerMenu,
        Some(9),
        &mut state,
        &mut cursor,
        &mut out,
    );
    assert!(
        consumed,
        "the frame's click belongs to the drag, not to a second pickup"
    );
    assert_eq!(
        out.iter().map(describe).collect::<Vec<_>>(),
        vec!["set(9,stonex8)"]
    );
    assert!(cursor.is_empty());
}

#[cfg(not(feature = "mobile_ui"))]
#[test]
fn a_sweep_spreads_over_every_slot_it_crossed() {
    let (acts, cursor) = gesture(
        Gamemode::Creative,
        &[],
        stack("stone", 9),
        vec![press(9), hold(10), hold(11), release(Some(11))],
    );
    assert_eq!(
        acts,
        vec![
            "set(9,stonex3)".to_string(),
            "set(10,stonex3)".to_string(),
            "set(11,stonex3)".to_string(),
        ]
    );
    assert!(cursor.is_empty());
}

#[cfg(feature = "mobile_ui")]
#[test]
fn a_touch_sweep_moves_the_stack_to_where_it_lifts() {
    let (acts, cursor) = gesture(
        Gamemode::Creative,
        &[],
        stack("stone", 9),
        vec![press(9), hold(10), hold(11), release(Some(11))],
    );
    assert_eq!(acts, vec!["set(11,stonex9)".to_string()]);
    assert!(cursor.is_empty());
}

#[cfg(feature = "mobile_ui")]
#[test]
fn a_touch_sweep_lifted_between_slots_keeps_the_stack() {
    let (acts, cursor) = gesture(
        Gamemode::Creative,
        &[],
        stack("stone", 9),
        vec![press(9), hold(10), release(None)],
    );
    assert!(acts.is_empty(), "unexpected {acts:?}");
    assert_eq!(cursor.count, 9);
}

#[cfg(feature = "mobile_ui")]
#[test]
fn a_release_with_no_slot_to_return_to_keeps_the_stack() {
    let snapshot = Snapshot {
        carried: stack("stone", 8),
        ..snap(Gamemode::Survival, &[])
    };
    let mut state = SlotState::default();
    let mut cursor = snapshot.carried.clone();
    let mut out = Vec::new();
    let input = GuiInput {
        left_release: true,
        ..Default::default()
    };
    let ctx = ScreenCtx {
        input: &input,
        vw: 400.0,
        vh: 240.0,
    };
    touch_release_place(
        &ctx,
        &snapshot,
        Layout::Stonecutter,
        Mode::Protocol,
        None,
        false,
        &mut state,
        &mut cursor,
        &mut out,
    );
    assert_eq!(out.len(), 0, "nothing is sent");
    assert_eq!(cursor.count, 8, "the stack the server holds stays in hand");
}

#[test]
fn a_stale_cursor_prediction_gives_up_eventually() {
    let snapshot = snap(Gamemode::Survival, &[]);
    let mut state = SlotState::default();
    state.set_cursor(stack("stone", 8), &snapshot);
    for _ in 0..COMMIT_MAX_FRAMES - 1 {
        state.retire_cursor(&snapshot);
        let cursor = state.cursor(&snapshot);
        state.set_cursor(cursor, &snapshot);
    }
    assert_eq!(state.cursor(&snapshot).count, 8, "still waiting");
    state.retire_cursor(&snapshot);
    assert!(
        state.cursor(&snapshot).is_empty(),
        "the server's cursor wins"
    );
}

#[test]
fn a_cursor_prediction_yields_to_the_next_server_update() {
    let before = snap(Gamemode::Survival, &[]);
    let mut state = SlotState::default();
    state.set_cursor(stack("stone", 1), &before);

    let landed = Snapshot {
        carried: stack("stone", 2),
        ..snap(Gamemode::Survival, &[])
    };
    state.retire_cursor(&landed);
    assert_eq!(state.cursor(&landed).count, 2);
}

#[test]
fn a_screen_change_forgets_the_predicted_cursor() {
    let snapshot = snap(Gamemode::Survival, &[]);
    let mut state = SlotState::default();
    state.set_cursor(stack("stone", 8), &snapshot);
    state.reset_for_screen_change();
    assert!(state.cursor(&snapshot).is_empty());
}

#[test]
fn a_stowed_creative_cursor_merges_then_fills_then_drops() {
    let slots = snap(
        Gamemode::Creative,
        &[(36, stack("stone", 60)), (37, stack("dirt", 1))],
    )
    .menu_slots;
    let mut out = Vec::new();
    stow_creative_cursor(stack("stone", 10), &slots, &mut out);
    assert_eq!(
        out.iter().map(describe).collect::<Vec<_>>(),
        vec!["set(36,stonex64)", "set(38,stonex6)"]
    );

    let full = vec![stack("dirt", 64); MENU_SLOTS];
    let mut out = Vec::new();
    stow_creative_cursor(stack("stone", 10), &full, &mut out);
    assert_eq!(
        out.iter().map(describe).collect::<Vec<_>>(),
        vec!["creative_drop(stonex10)"]
    );
}

#[test]
fn the_other_button_aborts_a_drag() {
    let abort = Frame {
        input: GuiInput {
            right_click: true,
            left_down: true,
            ..Default::default()
        },
        hovered: Some(11),
    };
    let (acts, cursor) = gesture(
        Gamemode::Creative,
        &[],
        stack("stone", 9),
        vec![press(9), hold(10), abort, release(Some(11))],
    );
    assert!(acts.is_empty(), "nothing is placed: {acts:?}");
    assert_eq!(cursor.count, 9, "the stack is still in hand");
}

#[test]
fn a_drag_never_starts_empty_handed() {
    let snapshot = snap(Gamemode::Creative, &[(9, stack("stone", 4))]);
    let mut state = SlotState::default();
    let mut cursor = SlotStack::default();
    let mut out = Vec::new();
    let input = GuiInput {
        left_click: true,
        left_down: true,
        ..Default::default()
    };
    let ctx = ScreenCtx {
        input: &input,
        vw: 400.0,
        vh: 240.0,
    };
    let consumed = drag_step(
        &ctx,
        &snapshot,
        Layout::PlayerMenu,
        Some(9),
        &mut state,
        &mut cursor,
        &mut out,
    );
    assert!(!consumed, "the click is the pickup path's");
    assert!(out.is_empty());
}

#[test]
fn a_stationary_clone_press_places_nothing() {
    let mid = Frame {
        input: GuiInput {
            middle_click: true,
            middle_down: true,
            ..Default::default()
        },
        hovered: Some(9),
    };
    let up = Frame {
        input: GuiInput::default(),
        hovered: Some(9),
    };
    let (acts, cursor) = gesture(Gamemode::Creative, &[], stack("stone", 8), vec![mid, up]);
    assert!(acts.is_empty(), "unexpected {acts:?}");
    assert_eq!(cursor.count, 8);
}

use azalea::entity::PlayerAbilities;
use azalea::entity::inventory::Inventory;
use azalea_inventory::ItemStack;
use azalea_registry::builtin::ItemKind;

fn az_stack(kind: ItemKind, count: i32) -> ItemStack {
    ItemStack::new(kind, count)
}

#[test]
fn azalea_predicts_a_left_drag() {
    let mut inv = Inventory::default();
    let abilities = PlayerAbilities::default();
    inv.carried = az_stack(ItemKind::Stone, 9);

    for status in [
        QuickCraftStatus::Start,
        QuickCraftStatus::Add { slot: 9 },
        QuickCraftStatus::Add { slot: 10 },
        QuickCraftStatus::Add { slot: 11 },
        QuickCraftStatus::End,
    ] {
        inv.simulate_click(
            &ClickOperation::QuickCraft(QuickCraftClick {
                kind: QuickCraftKind::Left,
                status,
            }),
            &abilities,
        );
    }

    let slots = inv.inventory_menu.slots();
    for slot in [9, 10, 11] {
        assert_eq!(slots[slot].count(), 3, "slot {slot} takes an even third");
    }
    assert!(inv.carried.is_empty(), "the whole stack left the cursor");
}

#[test]
fn azalea_drags_into_empty_slots() {
    let mut inv = Inventory::default();
    let abilities = PlayerAbilities::default();
    inv.carried = az_stack(ItemKind::Stone, 4);

    for status in [
        QuickCraftStatus::Start,
        QuickCraftStatus::Add { slot: 9 },
        QuickCraftStatus::Add { slot: 10 },
        QuickCraftStatus::End,
    ] {
        inv.simulate_click(
            &ClickOperation::QuickCraft(QuickCraftClick {
                kind: QuickCraftKind::Left,
                status,
            }),
            &abilities,
        );
    }

    let slots = inv.inventory_menu.slots();
    assert_eq!((slots[9].count(), slots[10].count()), (2, 2));
    assert!(inv.carried.is_empty());
}

#[test]
fn azalea_clears_the_cursor_on_either_outside_spelling() {
    for op in [
        ClickOperation::Pickup(PickupClick::LeftOutside),
        ClickOperation::Pickup(PickupClick::Left { slot: None }),
    ] {
        let mut inv = Inventory::default();
        inv.carried = az_stack(ItemKind::Stone, 12);
        inv.simulate_click(&op, &PlayerAbilities::default());
        assert!(inv.carried.is_empty(), "{op:?} left the cursor loaded");
    }
}

#[test]
fn azalea_drops_one_per_right_click_outside() {
    for op in [
        ClickOperation::Pickup(PickupClick::RightOutside),
        ClickOperation::Pickup(PickupClick::Right { slot: None }),
    ] {
        let mut inv = Inventory::default();
        inv.carried = az_stack(ItemKind::Stone, 3);
        inv.simulate_click(&op, &PlayerAbilities::default());
        assert_eq!(inv.carried.count(), 2, "{op:?} should drop exactly one");
        inv.simulate_click(&op, &PlayerAbilities::default());
        inv.simulate_click(&op, &PlayerAbilities::default());
        assert!(
            inv.carried.is_empty(),
            "{op:?} should empty the cursor at the third"
        );
    }
}

#[test]
fn azalea_keeps_both_menus_player_rows_in_step() {
    use azalea_inventory::{Menu, SlotList};

    let mut inv = Inventory::default();
    inv.id = 1;
    inv.container_menu = Some(Box::new(Menu::Crafting {
        result: ItemStack::Empty,
        grid: SlotList::default(),
        player: SlotList::default(),
    }));

    let player_first = inv.inventory_menu.player_slots_range();
    *inv.inventory_menu.slot_mut(*player_first.start()).unwrap() = az_stack(ItemKind::Stone, 5);
    inv.sync_player_slots(false);
    let container_first = inv.container_menu.as_ref().unwrap().player_slots_range();
    assert_eq!(
        inv.container_menu
            .as_ref()
            .unwrap()
            .slot(*container_first.start())
            .unwrap()
            .count(),
        5,
        "the crafting menu shows what the player menu was told"
    );

    *inv.container_menu
        .as_mut()
        .unwrap()
        .slot_mut(*container_first.start() + 1)
        .unwrap() = az_stack(ItemKind::Dirt, 7);
    inv.sync_player_slots(true);
    assert_eq!(
        inv.inventory_menu
            .slot(*player_first.start() + 1)
            .unwrap()
            .count(),
        7,
        "the player menu shows what the container was told"
    );
}

#[test]
fn azalea_keeps_a_click_into_the_container_s_player_rows() {
    use azalea_inventory::{Menu, SlotList};

    let mut inv = Inventory::default();
    inv.id = 1;
    inv.container_menu = Some(Box::new(Menu::Crafting {
        result: ItemStack::Empty,
        grid: SlotList::default(),
        player: SlotList::default(),
    }));
    inv.carried = az_stack(ItemKind::Stone, 5);

    let slot = *inv
        .container_menu
        .as_ref()
        .unwrap()
        .player_slots_range()
        .start();
    inv.simulate_click(
        &ClickOperation::Pickup(PickupClick::Left {
            slot: Some(slot as u16),
        }),
        &PlayerAbilities::default(),
    );

    assert!(inv.carried.is_empty(), "the whole stack went into the slot");
    assert_eq!(
        inv.menu().slot(slot).unwrap().count(),
        5,
        "the open menu, which is what the GUI and `changed_slots` read, keeps the click"
    );
    let player_slot = *inv.inventory_menu.player_slots_range().start();
    assert_eq!(
        inv.inventory_menu.slot(player_slot).unwrap().count(),
        5,
        "and the HUD's view follows it"
    );
}

#[test]
fn azalea_tracks_a_state_id_per_menu() {
    use azalea_inventory::{Menu, SlotList};

    let mut inv = Inventory::default();
    inv.id = 1;
    inv.container_menu = Some(Box::new(Menu::Crafting {
        result: ItemStack::Empty,
        grid: SlotList::default(),
        player: SlotList::default(),
    }));

    inv.container_state_id = 7;
    inv.state_id = 3;
    assert_eq!(
        inv.menu_state_id(),
        7,
        "a click in the container reports the container's"
    );

    inv.container_menu = None;
    assert_eq!(inv.menu_state_id(), 3);
}

#[test]
fn a_protocol_place_holds_its_preview_until_the_snapshot_catches_up() {
    let snapshot = Snapshot {
        carried: stack("stone", 8),
        ..snap(Gamemode::Survival, &[])
    };
    let mut state = SlotState::default();
    let mut cursor = snapshot.carried.clone();
    let mut out = Vec::new();

    fn step(
        input: GuiInput,
        snapshot: &Snapshot,
        state: &mut SlotState,
        cursor: &mut SlotStack,
        out: &mut Vec<InvAction>,
    ) {
        let ctx = ScreenCtx {
            input: &input,
            vw: 400.0,
            vh: 240.0,
        };
        drag_step(
            &ctx,
            snapshot,
            Layout::Chest(3),
            Some(9),
            state,
            cursor,
            out,
        );
    }

    let press = GuiInput {
        left_click: true,
        left_down: true,
        ..Default::default()
    };
    let release = GuiInput {
        left_release: true,
        ..Default::default()
    };
    step(press, &snapshot, &mut state, &mut cursor, &mut out);
    step(release, &snapshot, &mut state, &mut cursor, &mut out);

    assert_eq!(out.len(), 1, "one click queued");
    assert!(cursor.is_empty(), "the place is predicted at once");
    assert!(!state.drag.active());
    assert_eq!(
        state.menu_preview.slot(9).map(|s| s.count),
        Some(8),
        "the slot shows what is about to land in it"
    );

    let count = Layout::Chest(3).slot_count();
    for _ in 0..3 {
        step(
            GuiInput::default(),
            &snapshot,
            &mut state,
            &mut cursor,
            &mut out,
        );
        retire_menu_preview(&mut state.menu_preview, &snapshot, count);
    }
    assert_eq!(out.len(), 1, "the release must not re-fire");
    assert!(state.menu_preview.slot(9).is_some(), "still waiting");

    let mut applied = snap(Gamemode::Survival, &[(9, stack("stone", 8))]);
    let mut resized = applied.menu_slots.to_vec();
    resized.resize(count, SlotStack::default());
    applied.menu_slots = resized.into();
    retire_menu_preview(&mut state.menu_preview, &applied, count);
    assert!(state.menu_preview.slot(9).is_none());
}

#[test]
fn a_container_pickup_is_predicted() {
    let snapshot = snap(Gamemode::Survival, &[(3, stack("stone", 20))]);
    let mut out = Vec::new();
    let (cursor, preview) = slot_clicks(
        &left(),
        Mode::Protocol,
        Layout::Chest(3),
        3,
        &snapshot,
        &SlotStack::default(),
        &mut out,
    );
    assert_eq!(
        out.iter().map(describe).collect::<Vec<_>>(),
        vec!["pickup_left(3)"]
    );
    assert_eq!(cursor.count, 20);
    assert!(preview.unwrap()[3].is_empty());
}

#[test]
fn a_container_quick_move_is_left_to_the_server() {
    let snapshot = snap(Gamemode::Survival, &[(3, stack("stone", 20))]);
    let mut out = Vec::new();
    let shift = GuiInput {
        shift: true,
        ..left()
    };
    let (cursor, preview) = slot_clicks(
        &shift,
        Mode::Protocol,
        Layout::Chest(3),
        3,
        &snapshot,
        &SlotStack::default(),
        &mut out,
    );
    assert_eq!(out.len(), 1);
    assert!(cursor.is_empty());
    assert!(preview.is_none());
}

#[test]
fn an_output_slot_gives_its_whole_result_and_takes_nothing() {
    let snapshot = snap(Gamemode::Survival, &[(0, stack("stick", 4))]);
    let mut menu = MenuModel::for_layout(Layout::Crafting, &snapshot, SlotStack::default());
    menu.pickup(0, true);
    assert_eq!(menu.cursor.count, 4, "a right click takes the whole result");
    assert!(menu.slots[0].is_empty());

    let mut menu = MenuModel::for_layout(Layout::Crafting, &snapshot, stack("stick", 62));
    menu.pickup(0, false);
    assert_eq!(
        menu.cursor.count, 62,
        "no room for the result on the cursor"
    );
    assert_eq!(menu.slots[0].count, 4);

    let mut menu = MenuModel::for_layout(Layout::Crafting, &snapshot, stack("stick", 10));
    menu.pickup(0, false);
    assert_eq!(menu.cursor.count, 14);
}

#[test]
fn a_preview_yields_to_any_change_in_the_snapshot() {
    let before = snap(Gamemode::Survival, &[(0, stack("stick", 4))]);
    let mut preview = MenuPreview::default();
    let mut predicted = before.menu_slots.to_vec();
    predicted[0] = SlotStack::default();
    preview.set(predicted, &before);

    let crafted = snap(
        Gamemode::Survival,
        &[(0, stack("stick", 4)), (1, stack("oak_planks", 1))],
    );
    retire_menu_preview(&mut preview, &crafted, MENU_SLOTS);
    assert!(
        preview.slot(0).is_none(),
        "the bot's view replaces the guess"
    );
}

#[test]
fn a_landed_commit_retires_before_its_preview_can_double_count() {
    let carried = stack("stone", 2);
    let before = snap(Gamemode::Survival, &[]);
    let mut drag = dragging(DragKind::Right, &[9]);
    drag.commit(before.carried.clone());

    let (preview, _) = drag
        .slot_preview(Layout::Chest(3), 9, &before, &carried)
        .expect("the in-flight preview stands in for the click");
    assert_eq!(preview.count, 1);

    let mut landed = snap(Gamemode::Survival, &[(9, stack("stone", 1))]);
    landed.carried = stack("stone", 1);
    assert_eq!(
        drag.slot_preview(Layout::Chest(3), 9, &landed, &carried)
            .map(|(s, _)| s.count),
        Some(2),
        "drawn against the landed snapshot the preview would double the slot"
    );

    retire_committed_drag(&mut drag, &landed);
    assert!(
        drag.slot_preview(Layout::Chest(3), 9, &landed, &carried)
            .is_none()
    );
}

#[test]
fn a_new_press_supersedes_a_commit_still_in_flight() {
    let snapshot = snap(Gamemode::Survival, &[]);
    let mut state = SlotState::default();
    let mut cursor = stack("stone", 8);
    let mut out = Vec::new();

    state.drag = dragging(DragKind::Left, &[9]);
    state.drag.remainder = Some(0);
    state.drag.commit(snapshot.carried.clone());

    let press = GuiInput {
        left_click: true,
        left_down: true,
        ..Default::default()
    };
    let ctx = ScreenCtx {
        input: &press,
        vw: 400.0,
        vh: 240.0,
    };
    drag_step(
        &ctx,
        &snapshot,
        Layout::Chest(3),
        Some(11),
        &mut state,
        &mut cursor,
        &mut out,
    );

    assert!(state.drag.active(), "the new gesture owns the drag");
    assert!(!state.drag.committed);
    assert_eq!(
        state.drag.slots,
        vec![11],
        "only the slot the new sweep covers"
    );
    assert!(
        state
            .drag
            .slot_preview(Layout::Chest(3), 9, &snapshot, &cursor)
            .is_none(),
        "the superseded gesture stops drawing"
    );
    assert_eq!(
        state
            .drag
            .slot_preview(Layout::Chest(3), 11, &snapshot, &cursor)
            .map(|(s, _)| s.count),
        Some(8),
        "the new gesture draws its own preview, so the stack stays visible"
    );
}

#[test]
fn a_committed_preview_gives_up_eventually() {
    let snapshot = snap(Gamemode::Survival, &[]);
    let mut drag = dragging(DragKind::Left, &[9]);
    drag.commit(snapshot.carried.clone());
    for _ in 0..COMMIT_MAX_FRAMES {
        assert!(drag.committed);
        retire_committed_drag(&mut drag, &snapshot);
    }
    assert!(
        !drag.committed,
        "the preview gives up after {COMMIT_MAX_FRAMES} frames"
    );
}

fn bundle(items: Vec<SlotStack>) -> SlotStack {
    SlotStack {
        item: "bundle",
        count: 1,
        bundle: Some(std::sync::Arc::new(crate::session::BundleView {
            items,
            selected: -1,
            weight: Some(azalea_inventory::bundle::Fraction::ZERO),
            shows: true,
        })),
        ..Default::default()
    }
}

fn wheel(state: &mut SlotState, snap: &Snapshot, slot: Option<usize>, scroll: f32) -> Vec<String> {
    let input = GuiInput {
        scroll,
        ..Default::default()
    };
    let mut out = Vec::new();
    bundle_mouse(&input, snap, slot.map(|i| (i, i as i32)), state, &mut out);
    out.iter().map(describe).collect()
}

#[test]
fn the_wheel_selects_only_in_a_bundle_with_items() {
    let filled = [
        (9, bundle(vec![stack("stone", 1)])),
        (10, bundle(Vec::new())),
    ];
    let snap = snap(Gamemode::Survival, &filled);
    let mut state = SlotState::default();
    assert_eq!(
        wheel(&mut state, &snap, Some(9), 1.0),
        ["bundle_select(9,9,1)"]
    );
    assert!(state.wheel_on_bundle);

    let mut state = SlotState::default();
    assert!(wheel(&mut state, &snap, Some(10), 1.0).is_empty());
    assert!(!state.wheel_on_bundle);
}

#[test]
fn leaving_a_bundle_slot_unselects_it() {
    let snap = snap(
        Gamemode::Survival,
        &[(9, bundle(Vec::new())), (10, stack("stone", 1))],
    );
    let mut state = SlotState::default();
    assert!(wheel(&mut state, &snap, Some(9), 0.0).is_empty());
    assert!(wheel(&mut state, &snap, Some(9), 0.0).is_empty());
    assert_eq!(
        wheel(&mut state, &snap, Some(10), 0.0),
        ["bundle_select(9,9,0)"]
    );
    assert!(wheel(&mut state, &snap, None, 0.0).is_empty());
}

#[test]
fn a_quick_move_unselects_before_it_clicks() {
    let shift = GuiInput {
        left_click: true,
        shift: true,
        ..Default::default()
    };
    let (acts, _) = run(
        Gamemode::Survival,
        &[(9, bundle(Vec::new()))],
        SlotStack::default(),
        9,
        shift,
    );
    assert_eq!(acts[0], "bundle_select(9,9,0)");
    assert_eq!(acts.len(), 2);
}

#[test]
fn a_protocol_bundle_click_is_not_predicted() {
    let filled = [(9, bundle(Vec::new()))];
    let snapshot = snap(Gamemode::Survival, &filled);
    let mut out = Vec::new();
    let cursor = stack("stone", 4);
    let mut menu = MenuModel::for_layout(Layout::PlayerMenu, &snapshot, cursor.clone());
    let click = SlotClick::Pickup { right: false };
    apply_click(
        Mode::Protocol,
        Layout::PlayerMenu,
        click,
        9,
        &mut menu,
        &mut out,
    );
    assert_eq!(out.len(), 1);
    assert_eq!(menu.cursor, cursor);
}

#[test]
fn a_creative_bundle_click_carries_the_cursor_to_the_bot_thread() {
    let filled = [(9, bundle(Vec::new()))];
    let (acts, after) = run(
        Gamemode::Creative,
        &filled,
        SlotStack::default(),
        9,
        right(),
    );
    assert_eq!(acts, ["creative_bundle_click(9,true,x0)"]);
    assert!(after.is_empty());
}

fn answer(cursor: SlotStack) -> CreativeAnswer {
    CreativeAnswer {
        cursor,
        slots: vec![SlotStack::default(); MENU_SLOTS].into(),
    }
}

fn pending_click() -> SlotState {
    let mut state = SlotState::default();
    state.note_bundle_click(&[InvAction::CreativeBundleClick {
        slot: 9,
        right: true,
        cursor: Box::default(),
    }]);
    state
}

#[test]
fn a_landed_creative_click_is_the_cursor() {
    let snapshot = snap(Gamemode::Creative, &[]);
    let mut state = pending_click();
    assert!(state.clicks_held());
    let mut out = Vec::new();
    state.land_bundle_click(answer(stack("stone", 2)), &snapshot, &mut out);
    assert!(!state.clicks_held());
    assert!(out.is_empty());
    assert_eq!(state.cursor(&snapshot).count, 2);
}

#[test]
fn a_screen_closed_on_a_creative_click_stows_the_answer() {
    let snapshot = snap(Gamemode::Creative, &[]);
    let mut state = pending_click();
    assert!(state.stow_on_landing());
    state.reset_for_screen_change();

    let mut out = Vec::new();
    state.land_bundle_click(answer(stack("stone", 3)), &snapshot, &mut out);
    let acts: Vec<_> = out.iter().map(describe).collect();
    assert_eq!(acts.len(), 1);
    assert!(acts[0].contains("stone"), "{acts:?}");
    assert!(state.cursor(&snapshot).is_empty());

    let mut state = pending_click();
    assert!(state.stow_on_landing());
    let mut out = Vec::new();
    state.land_bundle_click(answer(SlotStack::default()), &snapshot, &mut out);
    assert!(out.is_empty());
}

#[test]
fn an_idle_screen_stows_its_own_cursor() {
    assert!(!SlotState::default().stow_on_landing());
}
