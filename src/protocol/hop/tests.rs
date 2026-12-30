use super::*;

fn hop() -> &'static Hop {
    Hop::v774()
}

fn ids() -> &'static Ids {
    &hop().ids
}

fn hop775() -> &'static Hop {
    Hop::v775()
}

fn ids775() -> &'static Ids {
    &hop775().ids
}

fn native_id(dir: Direction, name: &str) -> u32 {
    PacketTable::native()
        .id(Phase::Game, dir, name)
        .unwrap_or_else(|| panic!("{} has {name}", NATIVE.name))
}

fn native_serverbound(name: &str) -> u32 {
    native_id(Direction::Serverbound, name)
}

fn framed(id: u32, body: &[u8]) -> Box<[u8]> {
    frame(id, body)
}

#[test]
fn every_inbound_id_lands_on_the_same_name() {
    for (h, protocol) in [(hop(), 774), (hop775(), 775), (Hop::v776(), 776)] {
        let old = PacketTable::for_protocol(protocol).unwrap();
        let new = PacketTable::native();
        for wire in 0..old.count(Phase::Game, Direction::Clientbound) {
            let name = old
                .name_of(Phase::Game, Direction::Clientbound, wire as u32)
                .unwrap();
            let native = h.inbound_game[wire];
            assert_eq!(
                new.name_of(Phase::Game, Direction::Clientbound, native),
                Some(name),
                "{protocol} clientbound {wire} ({name}) landed wrong"
            );
        }
    }
}

fn suppressed(h: &Hop, protocol: i32) -> Vec<&'static str> {
    let old = PacketTable::for_protocol(protocol).unwrap();
    let new = PacketTable::native();
    let mut suppressed = Vec::new();
    for native in 0..new.count(Phase::Game, Direction::Serverbound) {
        let name = new
            .name_of(Phase::Game, Direction::Serverbound, native as u32)
            .unwrap();
        match h.outbound_game[native] {
            Some(wire) => {
                let landed = old.name_of(Phase::Game, Direction::Serverbound, wire);
                assert!(
                    landed == Some(name) || landed == older_name(name),
                    "{protocol}: {name} landed on {landed:?}"
                );
            }
            None => suppressed.push(name),
        }
    }
    suppressed.sort_unstable();
    suppressed
}

#[test]
fn every_outbound_id_lands_on_the_same_name_or_is_suppressed() {
    assert_eq!(
        suppressed(hop(), 774),
        ["attack", "punch", "set_game_rule", "spectator_action"],
        "774 has no packet of any of these names"
    );
    assert_eq!(suppressed(hop775(), 775), ["punch"]);
    assert_eq!(suppressed(Hop::v776(), 776), ["punch"]);
}

#[test]
fn a_renamed_packet_lands_on_its_older_name() {
    let native = native_serverbound("spectator_action") as usize;
    let wire = hop775().outbound_game[native].expect("775 has it under its old name");
    assert_eq!(
        PacketTable::v26_1_1().name_of(Phase::Game, Direction::Serverbound, wire),
        Some("spectate_entity")
    );
    assert_eq!(newer_name("spectate_entity"), Some("spectator_action"));
    assert_eq!(older_name("attack"), None);
}

#[test]
fn attack_is_rewritten_rather_than_suppressed() {
    let h = hop();
    let mut frame = Vec::new();
    write_varint(&mut frame, native_serverbound("attack") as i32);
    write_varint(&mut frame, 99);
    let out = h.outbound(ConnectionProtocol::Game, frame.into_boxed_slice());
    assert!(!out.is_empty(), "attacking must reach the server");

    let old = PacketTable::v1_21_11();
    let mut r = Reader::new(&out);
    assert_eq!(
        old.name_of(
            Phase::Game,
            Direction::Serverbound,
            r.varint().unwrap() as u32
        ),
        Some("interact")
    );
    assert_eq!(r.varint(), Some(99));
    assert_eq!(r.varint(), Some(ACTION_ATTACK));
}

#[test]
fn a_packet_774_never_had_is_dropped() {
    let h = hop();
    for name in ["set_game_rule", "spectator_action"] {
        let id = native_serverbound(name);
        let mut frame = Vec::new();
        write_varint(&mut frame, id as i32);
        frame.push(0);
        assert!(
            h.outbound(ConnectionProtocol::Game, frame.into_boxed_slice())
                .is_empty(),
            "{name} has no 774 id and must not be sent at someone else's"
        );
    }
}

#[test]
fn the_other_phases_pass_through_where_ids_agree() {
    let h = hop();
    for phase in [
        ConnectionProtocol::Handshake,
        ConnectionProtocol::Status,
        ConnectionProtocol::Login,
        ConnectionProtocol::Configuration,
    ] {
        let raw: Box<[u8]> = Box::new([0x03, 0xAA, 0xBB]);
        assert_eq!(&*h.inbound(phase, raw.clone()), &*raw);
        assert_eq!(&*h.outbound(phase, raw.clone()), &*raw);
    }
}

#[test]
fn a_truncated_frame_is_passed_through_untouched() {
    let h = hop();
    for raw in [vec![], vec![0x80], vec![0xFF, 0xFF]] {
        let raw: Box<[u8]> = raw.into_boxed_slice();
        assert_eq!(&*h.inbound(ConnectionProtocol::Game, raw.clone()), &*raw);
    }
}

#[test]
fn set_time_becomes_a_one_entry_clock_map() {
    let mut body = Vec::new();
    body.extend_from_slice(&1234u64.to_be_bytes());
    body.extend_from_slice(&600u64.to_be_bytes());
    body.push(1);
    let out = set_time(ids(), &body).expect("17 bytes is a whole packet");

    let mut r = Reader::new(&out);
    assert_eq!(r.u64(), Some(1234));
    assert_eq!(r.count(), Some(1), "exactly one clock, for the fallback");
    assert_eq!(r.varint(), Some(0));
    assert_eq!(r.varint(), Some(600), "day time became total ticks");
    assert_eq!(r.take(4), Some(&0f32.to_be_bytes()[..]));
    assert_eq!(r.take(4), Some(&1f32.to_be_bytes()[..]));
    assert_eq!(r.remaining(), 0);
}

#[test]
fn a_frozen_day_time_becomes_a_rate_of_zero() {
    let mut body = Vec::new();
    body.extend_from_slice(&0u64.to_be_bytes());
    body.extend_from_slice(&18000u64.to_be_bytes());
    body.push(0);
    let out = set_time(ids(), &body).unwrap();
    let mut r = Reader::new(&out);
    r.u64();
    r.count();
    r.varint();
    assert_eq!(r.varint(), Some(18000));
    r.take(4);
    assert_eq!(r.take(4), Some(&0f32.to_be_bytes()[..]));
}

#[test]
fn a_short_set_time_does_not_rewrite() {
    assert!(set_time(ids(), &[0u8; 16]).is_none());
}

#[test]
fn attack_becomes_an_interact_action() {
    let mut body = Vec::new();
    write_varint(&mut body, 42);
    let out = interact(&body, true).unwrap();
    let mut r = Reader::new(&out);
    assert_eq!(r.varint(), Some(42));
    assert_eq!(r.varint(), Some(ACTION_ATTACK));
    assert_eq!(r.u8(), Some(0), "no player_input has said shift");
    assert_eq!(r.remaining(), 0);
}

fn sent_774(t: &mut Translator, name: &str, body: &[u8]) -> Vec<u8> {
    use azalea::connection::PacketTranslator as _;
    let out = t.outbound(
        ConnectionProtocol::Game,
        framed(native_serverbound(name), body),
    );
    let mut r = Reader::new(&out);
    let id = r.varint().expect("a frame") as u32;
    assert_eq!(
        PacketTable::v1_21_11().name_of(Phase::Game, Direction::Serverbound, id),
        Some("interact")
    );
    r.rest().to_vec()
}

#[test]
fn a_774_attack_carries_the_sneak_state() {
    use azalea::connection::PacketTranslator as _;
    let mut t = Translator::for_protocol(774).unwrap();
    let input = native_serverbound("player_input");
    let mut entity = Vec::new();
    write_varint(&mut entity, 42);

    let _ = t.outbound(ConnectionProtocol::Game, framed(input, &[1 | INPUT_SHIFT]));
    let mut want = entity.clone();
    write_varint(&mut want, ACTION_ATTACK);
    want.push(1);
    assert_eq!(sent_774(&mut t, "attack", &entity), want);

    let _ = t.outbound(ConnectionProtocol::Game, framed(input, &[1]));
    *want.last_mut().unwrap() = 0;
    assert_eq!(sent_774(&mut t, "attack", &entity), want);
}

#[test]
fn interact_keeps_the_hand_and_drops_the_location() {
    for location in [
        vec![0x00],
        vec![0x01, 0x02, 0xAA, 0xBB, 0xCC, 0xDD],
        vec![0x05, 0x02, 0xAA, 0xBB, 0xCC, 0xDD, 0x81, 0x01],
    ] {
        let mut body = Vec::new();
        write_varint(&mut body, 7);
        write_varint(&mut body, 1);
        body.extend_from_slice(&location);
        body.push(1);
        let out = interact(&body, false)
            .unwrap_or_else(|| panic!("location {location:?} was not skipped"));
        let mut r = Reader::new(&out);
        assert_eq!(r.varint(), Some(7));
        assert_eq!(r.varint(), Some(ACTION_INTERACT));
        assert_eq!(r.varint(), Some(1), "off hand survived");
        assert_eq!(r.u8(), Some(1), "sneaking survived");
        assert_eq!(r.remaining(), 0);
    }
}

#[test]
fn a_774_armour_stand_is_interacted_at() {
    use azalea_core::delta::LpVec3;
    use azalea_core::position::Vec3;

    let _hint = NAME_TAG_HINT.lock().unwrap_or_else(|e| e.into_inner());
    note_held_name_tag(false, false);
    note_held_name_tag(true, false);
    let mut t = with_a_stand();

    let location = LpVec3::from_vec3(Vec3 {
        x: 0.25,
        y: 1.5,
        z: -0.125,
    });
    let interact_on = |entity: i32| {
        let mut body = Vec::new();
        write_varint(&mut body, entity);
        write_varint(&mut body, 1);
        body.extend(encoded(&location));
        body.push(1);
        body
    };

    let out = sent_774(&mut t, "interact", &interact_on(11));
    let mut r = Reader::new(&out);
    assert_eq!(r.varint(), Some(11));
    assert_eq!(r.varint(), Some(ACTION_INTERACT_AT));
    let at = location.to_vec3();
    for (decoded, sent) in [(at.x, 0.25), (at.y, 1.5), (at.z, -0.125)] {
        let got = f32::from_be_bytes(r.take(4).unwrap().try_into().unwrap());
        assert_eq!(got, decoded as f32);
        assert!(
            (f64::from(got) - sent).abs() < 1e-3,
            "{got} is not near {sent}"
        );
    }
    assert_eq!(r.varint(), Some(1), "the hand follows the location");
    assert_eq!(
        r.u8(),
        Some(1),
        "the interact's own flag, not the tracked one"
    );
    assert_eq!(r.remaining(), 0);

    let mut want = Vec::new();
    for v in [12, ACTION_INTERACT, 1] {
        write_varint(&mut want, v);
    }
    want.push(1);
    assert_eq!(sent_774(&mut t, "interact", &interact_on(12)), want);
}

static NAME_TAG_HINT: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn with_a_stand() -> Translator {
    use azalea::connection::PacketTranslator as _;

    let mut t = Translator::for_protocol(774).unwrap();
    let add_entity = PacketTable::v1_21_11()
        .id(Phase::Game, Direction::Clientbound, "add_entity")
        .unwrap();
    let stand_774 = ids()
        .from_native
        .map(IdSpace::EntityType, EntityKind::ArmorStand.to_u32() as i32)
        .expect("774 has armor_stand");
    let _ = t.inbound(
        ConnectionProtocol::Game,
        framed(add_entity, &add_entity_bytes(stand_774, 0)),
    );
    t
}

#[test]
fn a_774_armour_stand_is_named_through_interact() {
    use azalea_core::delta::LpVec3;
    use azalea_core::position::Vec3;

    let _hint = NAME_TAG_HINT.lock().unwrap_or_else(|e| e.into_inner());
    let mut t = with_a_stand();
    let location = LpVec3::from_vec3(Vec3 {
        x: 0.25,
        y: 1.5,
        z: -0.125,
    });
    let mut main_hand = Vec::new();
    write_varint(&mut main_hand, 11);
    write_varint(&mut main_hand, 0);
    main_hand.extend(encoded(&location));
    main_hand.push(0);
    let action = |out: &[u8]| {
        let mut r = Reader::new(out);
        assert_eq!(r.varint(), Some(11));
        r.varint()
    };

    note_held_name_tag(false, true);
    note_held_name_tag(true, false);
    let mut want = Vec::new();
    for v in [11, ACTION_INTERACT, 0] {
        write_varint(&mut want, v);
    }
    want.push(0);
    assert_eq!(sent_774(&mut t, "interact", &main_hand), want);

    note_held_name_tag(false, false);
    assert_eq!(
        action(sent_774(&mut t, "interact", &main_hand).as_slice()),
        Some(ACTION_INTERACT_AT)
    );

    note_held_name_tag(true, true);
    assert_eq!(
        action(sent_774(&mut t, "interact", &main_hand).as_slice()),
        Some(ACTION_INTERACT_AT)
    );

    note_held_name_tag(true, false);
}

const BELOW_FIRST_RUN: i32 = 100;
const FIRST_RUN: i32 = 1381;
const SECOND_RUN: i32 = 2500;
const LAST_RUN: i32 = 20000;

fn moved(id: i32) -> i32 {
    state(ids(), id).unwrap_or_else(|| panic!("774 state {id} does not map"))
}

fn container_bytes(bits: u8, palette: &[i32], packed: &[u64]) -> Vec<u8> {
    let mut out = vec![bits];
    if bits == 0 {
        write_varint(&mut out, palette[0]);
        return out;
    }
    if !palette.is_empty() {
        write_varint(&mut out, palette.len() as i32);
        for id in palette {
            write_varint(&mut out, *id);
        }
    }
    for word in packed {
        out.extend_from_slice(&word.to_be_bytes());
    }
    out
}

fn empty_biomes() -> Vec<u8> {
    container_bytes(0, &[7], &[])
}

fn section_bytes(states: &[u8]) -> Vec<u8> {
    let mut out = vec![0x01, 0x00];
    out.extend_from_slice(states);
    out.extend_from_slice(&empty_biomes());
    out
}

#[test]
fn a_section_gains_a_fluid_count_and_keeps_its_block_count() {
    let out = sections(
        ids(),
        &section_bytes(&container_bytes(0, &[FIRST_RUN], &[])),
    )
    .expect("a whole section");
    let mut r = Reader::new(&out);
    assert_eq!(r.take(2), Some(&[0x01, 0x00][..]), "block count survived");
    assert_eq!(r.take(2), Some(&[0x00, 0x00][..]), "fluid count was added");
    assert_eq!(r.u8(), Some(0), "still a single-value palette");
    assert_eq!(r.varint(), Some(moved(FIRST_RUN)));
}

#[test]
fn an_indirect_palette_is_remapped_and_its_indices_are_not() {
    let palette = [BELOW_FIRST_RUN, FIRST_RUN, SECOND_RUN, LAST_RUN];
    let packed = [0x0123_4567_89AB_CDEFu64; 4096 / (64 / 4)];
    let states = container_bytes(4, &palette, &packed);
    let out = sections(ids(), &section_bytes(&states)).expect("a whole section");

    let mut r = Reader::new(&out);
    r.take(4);
    assert_eq!(r.u8(), Some(4));
    assert_eq!(r.count(), Some(palette.len()));
    for id in palette {
        assert_eq!(r.varint(), Some(moved(id)));
    }
    for word in packed {
        assert_eq!(
            r.u64(),
            Some(word),
            "an index into the palette is not an id and must not move"
        );
    }
}

#[test]
fn a_direct_palette_is_unpacked_remapped_and_repacked() {
    const BITS: usize = 15;
    let per_long = 64 / BITS;
    let ids: Vec<i32> = (0..SECTION_STATES)
        .map(|i| match i % 4 {
            0 => BELOW_FIRST_RUN,
            1 => FIRST_RUN,
            2 => SECOND_RUN,
            _ => LAST_RUN,
        })
        .collect();

    let pack = |values: &[i32]| -> Vec<u64> {
        let mut out = vec![0u64; SECTION_STATES.div_ceil(per_long)];
        for (i, id) in values.iter().enumerate() {
            out[i / per_long] |= (*id as u64) << ((i % per_long) * BITS);
        }
        out
    };

    let states = container_bytes(BITS as u8, &[], &pack(&ids));
    let out = sections(self::ids(), &section_bytes(&states)).expect("a whole section");

    const OUT_BITS: usize = 16;
    let expected: Vec<i32> = ids.iter().map(|id| moved(*id)).collect();
    let mut repacked = vec![0u64; SECTION_STATES.div_ceil(64 / OUT_BITS)];
    for (i, id) in expected.iter().enumerate() {
        repacked[i / (64 / OUT_BITS)] |= (*id as u64) << ((i % (64 / OUT_BITS)) * OUT_BITS);
    }
    let mut r = Reader::new(&out);
    r.take(4);
    assert_eq!(
        r.u8(),
        Some(OUT_BITS as u8),
        "widened to this client's global width"
    );
    for word in repacked {
        assert_eq!(r.u64(), Some(word));
    }
    assert_eq!(global_bits(self::ids()), (15, 16));
}

#[test]
fn every_section_in_the_blob_is_rewritten() {
    let one = section_bytes(&container_bytes(0, &[FIRST_RUN], &[]));
    let blob: Vec<u8> = one.iter().chain(&one).chain(&one).copied().collect();
    let out = sections(ids(), &blob).expect("three whole sections");
    assert_eq!(out.len(), blob.len() + 3 * 2, "one fluid count each");
    let mut r = Reader::new(&out);
    for _ in 0..3 {
        r.take(4);
        r.u8();
        assert_eq!(r.varint(), Some(moved(FIRST_RUN)));
        r.u8();
        r.varint();
    }
    assert_eq!(r.remaining(), 0);
}

#[test]
fn the_chunk_packet_keeps_its_head_and_tail() {
    let blob = section_bytes(&container_bytes(0, &[SECOND_RUN], &[]));
    let tail = [0x00u8, 1, 0, 0, 0, 0, 0, 0, 0, 5, 0, 0, 0, 0, 0];
    let translated_tail = [0x00u8, 1, 5, 0, 0, 0, 0, 0];

    let mut body = Vec::new();
    body.extend_from_slice(&1i32.to_be_bytes());
    body.extend_from_slice(&(-2i32).to_be_bytes());
    write_varint(&mut body, 1);
    write_varint(&mut body, 4);
    write_varint(&mut body, 2);
    body.extend_from_slice(&7u64.to_be_bytes());
    body.extend_from_slice(&9u64.to_be_bytes());
    let head_len = body.len();
    write_varint(&mut body, blob.len() as i32);
    body.extend_from_slice(&blob);
    body.extend_from_slice(&tail);

    let out = level_chunk(ids(), &body).expect("a whole chunk");
    assert_eq!(&out[..head_len], &body[..head_len], "head is untouched");
    let mut r = Reader::new(&out[head_len..]);
    assert_eq!(
        r.count(),
        Some(blob.len() + 2),
        "the length prefix grew by the one fluid count"
    );
    r.take(blob.len() + 2);
    assert_eq!(
        r.rest(),
        translated_tail,
        "no block entities, and the masks reshaped"
    );
}

#[test]
fn a_truncated_chunk_does_not_rewrite() {
    assert!(level_chunk(ids(), &[]).is_none());
    assert!(matches!(
        sections(ids(), &[0x01]),
        Err(Failure {
            bail: Bail::Short,
            ..
        })
    ));
    let short = sections(ids(), &section_bytes(&container_bytes(4, &[1], &[0; 2])));
    assert!(matches!(
        short,
        Err(Failure {
            bail: Bail::Short,
            section: 0,
            part: "block states",
            ..
        })
    ));
}

#[test]
fn an_unmappable_state_says_which_id_stopped_it() {
    let past_the_end = (0..)
        .find(|id| state(ids(), *id).is_none())
        .expect("the table ends somewhere");

    let single = sections(
        ids(),
        &section_bytes(&container_bytes(0, &[past_the_end], &[])),
    );
    assert!(matches!(
        single,
        Err(Failure {
            bail: Bail::NoTarget(id),
            part: "block states",
            ..
        }) if id == past_the_end
    ));

    let indirect = sections(
        ids(),
        &section_bytes(&container_bytes(4, &[past_the_end], &[0; 256])),
    );
    assert!(matches!(
        indirect,
        Err(Failure { bail: Bail::NoTarget(id), .. }) if id == past_the_end
    ));

    let mut packed = [0u64; 1024];
    packed[0] = u64::try_from(past_the_end).expect("a positive id");
    let direct = sections(ids(), &section_bytes(&container_bytes(15, &[], &packed)));
    assert!(matches!(
        direct,
        Err(Failure { bail: Bail::NoTarget(id), .. }) if id == past_the_end
    ));
}

#[test]
fn a_rewritten_column_decodes_in_azalea() {
    let palette = [BELOW_FIRST_RUN, FIRST_RUN, SECOND_RUN, LAST_RUN];
    let one = section_bytes(&container_bytes(4, &palette, &[0x3210_3210_3210_3210; 256]));
    let mut blob = Vec::new();
    for _ in 0..24 {
        blob.extend_from_slice(&one);
    }

    let out = sections(ids(), &blob).expect("a whole column");
    let chunk = azalea_world::Chunk::read_with_dimension_height(
        &mut std::io::Cursor::new(&out[..]),
        384,
        -64,
        &[],
    )
    .expect("azalea decodes the rewritten column");
    assert_eq!(chunk.sections.len(), 24, "one section per sixteen blocks");
    assert_eq!(
        chunk.sections[0].fluid_count, 0,
        "the invented fluid count landed where 775 reads it"
    );
}

#[test]
fn a_narrow_block_container_is_read_at_vanillas_width() {
    let palette = [BELOW_FIRST_RUN, FIRST_RUN, SECOND_RUN, LAST_RUN];
    let one = section_bytes(&container_bytes(2, &palette, &[0x3210_3210_3210_3210; 256]));
    let mut blob = Vec::new();
    for _ in 0..24 {
        blob.extend_from_slice(&one);
    }

    let out = sections(ids(), &blob).expect("a whole column");
    assert_eq!(out[4], 4, "the stored width goes out, not the sent one");
    let chunk = azalea_world::Chunk::read_with_dimension_height(
        &mut std::io::Cursor::new(&out[..]),
        384,
        -64,
        &[],
    )
    .expect("azalea decodes the rewritten column");
    assert_eq!(chunk.sections.len(), 24);
    assert_eq!(chunk.sections[23].states.bits_per_entry, 4);
}

#[test]
fn the_failure_names_its_section() {
    let good = section_bytes(&container_bytes(0, &[FIRST_RUN], &[]));
    let bad = section_bytes(&container_bytes(0, &[i32::MAX], &[]));
    let mut blob = good.clone();
    blob.extend_from_slice(&good);
    blob.extend_from_slice(&bad);
    assert!(matches!(
        sections(ids(), &blob),
        Err(Failure {
            bail: Bail::NoTarget(_),
            section: 2,
            ..
        })
    ));
}

#[test]
fn a_block_update_moves_its_state() {
    let mut body = vec![0u8; 8];
    body[7] = 0x2A;
    write_varint(&mut body, LAST_RUN);
    let out = block_update(ids(), &body).unwrap();
    let mut r = Reader::new(&out);
    assert_eq!(r.take(8), Some(&body[..8]), "the position is untouched");
    assert_eq!(r.varint(), Some(moved(LAST_RUN)));
    assert_eq!(r.remaining(), 0);
}

#[test]
fn a_section_update_moves_states_and_keeps_positions() {
    let changes = [
        (FIRST_RUN, 0xABCu64),
        (SECOND_RUN, 0x001),
        (LAST_RUN, 0xFFF),
    ];
    let mut body = vec![0u8; 8];
    write_varint(&mut body, changes.len() as i32);
    for (id, pos) in changes {
        write_varlong(&mut body, ((*&id as u64) << 12 | pos) as i64);
    }

    let out = section_blocks_update(ids(), &body).unwrap();
    let mut r = Reader::new(&out);
    assert_eq!(r.take(8), Some(&[0u8; 8][..]));
    assert_eq!(r.count(), Some(changes.len()));
    for (id, pos) in changes {
        let packed = r.varlong().unwrap() as u64;
        assert_eq!(packed & 0xFFF, pos, "the position moved");
        assert_eq!(i32::try_from(packed >> 12).unwrap(), moved(id));
    }
    assert_eq!(r.remaining(), 0);
}

#[test]
fn an_impossible_state_does_not_rewrite() {
    let mut body = vec![0u8; 8];
    write_varint(&mut body, 29_671);
    assert!(block_update(ids(), &body).is_none());
}

const ITEM_AT_THE_SEAM: i32 = 230;
const COMPONENT_AT_THE_SEAM: i32 = 41;
const COMPONENT_AT_THE_SEAM_NATIVE: i32 = 45;
const ITEM_AT_THE_SEAM_NATIVE: i32 = 300;
const COW_VARIANT_774: i32 = 22;
const COW_VARIANT_775: i32 = 23;

fn translated(f: impl FnOnce(&mut Reader, &mut Vec<u8>) -> Option<()>, body: &[u8]) -> Vec<u8> {
    let mut r = Reader::new(body);
    let mut out = Vec::new();
    f(&mut r, &mut out).expect("a whole value");
    assert_eq!(r.remaining(), 0, "the walker did not consume the input");
    out
}

#[test]
fn the_item_stack_serializer_is_where_we_think() {
    let mut probe = Vec::new();
    write_varint(&mut probe, SERIALIZER_ITEM_STACK);
    write_varint(&mut probe, 0);
    let mut cursor = std::io::Cursor::new(&probe[..]);
    assert!(matches!(
        azalea::entity::EntityDataValue::azalea_read(&mut cursor),
        Ok(azalea::entity::EntityDataValue::ItemStack(_))
    ));
}

#[test]
fn an_empty_stack_is_a_count_and_nothing_else() {
    let mut body = Vec::new();
    write_varint(&mut body, 0);
    assert_eq!(translated(|r, out| item_stack(ids(), r, out), &body), body);
}

#[test]
fn a_stack_moves_its_item_and_its_component_names() {
    let mut body = Vec::new();
    write_varint(&mut body, 3);
    write_varint(&mut body, ITEM_AT_THE_SEAM);
    write_varint(&mut body, 0);
    write_varint(&mut body, 2);
    write_varint(&mut body, COMPONENT_AT_THE_SEAM - 1);
    write_varint(&mut body, COMPONENT_AT_THE_SEAM);

    let out = translated(|r, out| item_stack(ids(), r, out), &body);
    let mut r = Reader::new(&out);
    assert_eq!(r.varint(), Some(3), "the count is not an id");
    assert_eq!(r.varint(), Some(ITEM_AT_THE_SEAM_NATIVE));
    assert_eq!(r.count(), Some(0));
    assert_eq!(r.count(), Some(2));
    assert_eq!(
        r.varint(),
        Some(COMPONENT_AT_THE_SEAM - 1),
        "below the seam"
    );
    assert_eq!(r.varint(), Some(COMPONENT_AT_THE_SEAM_NATIVE), "at it");
    assert_eq!(r.remaining(), 0);
}

#[test]
fn an_advancement_icon_becomes_a_template() {
    let nbt_string = |out: &mut Vec<u8>, s: &[u8]| {
        out.push(8);
        out.extend_from_slice(&(s.len() as u16).to_be_bytes());
        out.extend_from_slice(s);
    };
    let mut head = vec![0u8];
    write_varint(&mut head, 1);
    identifier(&mut Reader::new(b"\x0dminecraft:a/b"), &mut head).unwrap();
    head.push(0);
    head.push(1);
    nbt_string(&mut head, b"title");
    nbt_string(&mut head, b"description");

    let mut body = head.clone();
    write_varint(&mut body, 1);
    write_varint(&mut body, ITEM_AT_THE_SEAM);
    write_varint(&mut body, 0);
    write_varint(&mut body, 0);
    let xy = [0x3F, 0x80, 0, 0, 0x40, 0, 0, 0];
    let mut display_tail = Vec::new();
    write_varint(&mut display_tail, 2);
    display_tail.extend_from_slice(&0i32.to_be_bytes());
    let mut holder_tail = Vec::new();
    write_varint(&mut holder_tail, 1);
    write_varint(&mut holder_tail, 1);
    identifier(&mut Reader::new(b"\x04crit"), &mut holder_tail).unwrap();
    holder_tail.push(0);
    let rest = [0, 0, 1];
    body.extend_from_slice(&display_tail);
    body.extend_from_slice(&xy);
    body.extend_from_slice(&holder_tail);
    body.extend_from_slice(&rest);

    let out = update_advancements(ids(), &body).expect("rewrites");
    let mut want = head;
    write_varint(&mut want, ITEM_AT_THE_SEAM_NATIVE);
    write_varint(&mut want, 1);
    write_varint(&mut want, 0);
    write_varint(&mut want, 0);
    want.extend_from_slice(&display_tail);
    want.extend_from_slice(&holder_tail);
    want.extend_from_slice(&xy);
    want.extend_from_slice(&rest);
    assert_eq!(&out[..], &want[..]);
}

#[test]
fn a_damage_resistant_tag_becomes_a_named_holder_set() {
    let kind = DataComponentKind::DamageResistant;
    let id = kind.to_u32() as i32;
    assert_eq!(
        ids().from_native.map(IdSpace::DataComponentType, id),
        Some(id),
        "below the seam, so only the payload moves"
    );
    let tag = b"minecraft:is_fire";
    let mut payload_774 = Vec::new();
    write_varint(&mut payload_774, tag.len() as i32);
    payload_774.extend_from_slice(tag);

    let mut body = Vec::new();
    write_varint(&mut body, 1);
    write_varint(&mut body, 1);
    write_varint(&mut body, 1);
    write_varint(&mut body, 0);
    write_varint(&mut body, id);
    body.extend_from_slice(&payload_774);

    let out = translated(|r, out| item_stack(ids(), r, out), &body);
    let mut cursor = std::io::Cursor::new(&out[..]);
    let stack = azalea_inventory::ItemStack::azalea_read(&mut cursor).expect("decodes as 775");
    assert_eq!(cursor.position() as usize, out.len());
    assert!(!stack.is_empty());

    let mut payload_775 = Vec::new();
    write_varint(&mut payload_775, 0);
    payload_775.extend_from_slice(&payload_774);
    let back = translated(
        |r, out| {
            nested(ids(), Way::Out, kind, r, out)
                .filter(|&b| b)
                .map(|_| ())
        },
        &payload_775,
    );
    assert_eq!(back, payload_774);
}

#[test]
fn an_equippable_moves_both_sounds_and_keeps_what_follows_aligned() {
    use azalea_inventory::components::{EquipmentSlot, Equippable, MaxStackSize};
    use azalea_registry::Holder;
    use azalea_registry::builtin::SoundEvent;

    let sound_native = ids()
        .to_native
        .map(IdSpace::SoundEvent, SOUND_774)
        .expect("774 sound 280 exists in 26.2");
    let wire = Equippable {
        slot: EquipmentSlot::Feet,
        equip_sound: Holder::Reference(SoundEvent::from_u32(SOUND_774 as u32).unwrap()),
        shearing_sound: Holder::Direct(azalea_core::sound::CustomSound {
            sound_id: "custom:clank".into(),
            range: Some(8.0),
        }),
        asset_id: Some("minecraft:iron".into()),
        ..Equippable::new()
    };
    let kind = DataComponentKind::Equippable;
    let id = kind.to_u32() as i32;
    assert_eq!(
        ids().to_native.map(IdSpace::DataComponentType, id),
        Some(id),
        "below the seam, so only the payload moves"
    );

    let mut body = Vec::new();
    write_varint(&mut body, 1);
    write_varint(&mut body, 1);
    write_varint(&mut body, 2);
    write_varint(&mut body, 0);
    write_varint(&mut body, id);
    wire.azalea_write(&mut body).unwrap();
    write_varint(&mut body, DataComponentKind::MaxStackSize.to_u32() as i32);
    write_varint(&mut body, 7);

    let out = translated(|r, out| item_stack(ids(), r, out), &body);
    let mut cursor = std::io::Cursor::new(&out[..]);
    let stack = azalea_inventory::ItemStack::azalea_read(&mut cursor).expect("decodes as 775");
    assert_eq!(cursor.position() as usize, out.len());
    let azalea_inventory::ItemStack::Present(data) = stack else {
        panic!("a present stack");
    };
    let got = data.component_patch.get::<Equippable>().expect("kept");
    assert_eq!(got.slot, EquipmentSlot::Feet);
    assert_eq!(
        got.equip_sound,
        Holder::Reference(SoundEvent::from_u32(sound_native as u32).unwrap()),
        "the reference moved"
    );
    assert_eq!(
        got.shearing_sound, wire.shearing_sound,
        "the inline sound did not"
    );
    assert_eq!(got.asset_id, wire.asset_id);
    assert_eq!(
        data.component_patch.get::<MaxStackSize>().map(|m| m.count),
        Some(7),
        "the component after it is intact"
    );
}

fn walked(ids: &Ids, way: Way, kind: DataComponentKind, payload: &[u8]) -> Vec<u8> {
    translated(
        |r, out| nested(ids, way, kind, r, out).filter(|&b| b).map(|_| ()),
        payload,
    )
}

fn encoded<T: AzBuf>(value: &T) -> Vec<u8> {
    let mut out = Vec::new();
    value.azalea_write(&mut out).unwrap();
    out
}

#[test]
fn a_tools_direct_blocks_move() {
    use azalea_inventory::components::{Tool, ToolRule};
    use azalea_registry::HolderSet;
    use azalea_registry::builtin::BlockKind;

    let tool = |blocks: Vec<i32>| Tool {
        rules: vec![
            ToolRule {
                blocks: HolderSet::Direct {
                    contents: blocks
                        .iter()
                        .map(|&b| BlockKind::from_u32(b as u32).unwrap())
                        .collect(),
                },
                speed: Some(4.0),
                correct_for_drops: Some(true),
            },
            ToolRule {
                blocks: HolderSet::Named {
                    key: "minecraft:mineable/pickaxe".into(),
                    contents: vec![],
                },
                speed: None,
                correct_for_drops: None,
            },
        ],
        damage_per_block: 2,
        ..Tool::new()
    };
    let kind = DataComponentKind::Tool;
    for (ids, wire, native) in [
        (ids775(), vec![1, 998], vec![1, 1115]),
        (ids(), vec![157, 158], vec![200, 202]),
    ] {
        for (w, n) in wire.iter().zip(&native) {
            assert_eq!(
                ids.to_native.map(IdSpace::Block, *w),
                Some(*n),
                "the table says so"
            );
        }
        assert_eq!(
            walked(ids, Way::In, kind, &encoded(&tool(wire.clone()))),
            encoded(&tool(native.clone()))
        );
        assert_eq!(
            walked(ids, Way::Out, kind, &encoded(&tool(native))),
            encoded(&tool(wire))
        );
    }
}

#[test]
fn an_equippables_allowed_entities_move() {
    use azalea_inventory::components::{EquipmentSlot, Equippable};
    use azalea_registry::HolderSet;

    let saddle = |entities: [i32; 2]| Equippable {
        slot: EquipmentSlot::Saddle,
        allowed_entities: Some(HolderSet::Direct {
            contents: entities
                .iter()
                .map(|&e| EntityKind::from_u32(e as u32).unwrap())
                .collect(),
        }),
        ..Equippable::new()
    };
    assert_eq!(ids775().to_native.map(IdSpace::EntityType, 130), Some(134));
    let kind = DataComponentKind::Equippable;
    assert_eq!(
        walked(ids775(), Way::In, kind, &encoded(&saddle([5, 130]))),
        encoded(&saddle([6, 134]))
    );
    assert_eq!(
        walked(ids775(), Way::Out, kind, &encoded(&saddle([6, 134]))),
        encoded(&saddle([5, 130]))
    );
}

#[test]
fn an_inline_instrument_or_song_moves_its_sound() {
    use azalea_inventory::components::{
        Instrument, InstrumentData, JukeboxPlayable, JukeboxSongData,
    };
    use azalea_registry::Holder;
    use azalea_registry::builtin::SoundEvent;

    let native = ids775().to_native.map(IdSpace::SoundEvent, 300).unwrap();
    assert_ne!(native, 300, "pick a sound that moved");
    let sound = |id: i32| Holder::Reference(SoundEvent::from_u32(id as u32).unwrap());
    let horn = |id| Instrument {
        value: Holder::Direct(InstrumentData {
            sound_event: sound(id),
            use_duration: 7.0,
            range: 256.0,
            durability_damage: 0,
            description: "horn".into(),
        }),
    };
    let disc = |id| JukeboxPlayable {
        value: Holder::Direct(JukeboxSongData {
            sound_event: sound(id),
            description: "song".into(),
            length_in_seconds: 90.0,
            comparator_output: 4,
        }),
    };
    let horn_kind = DataComponentKind::Instrument;
    let disc_kind = DataComponentKind::JukeboxPlayable;
    assert_eq!(
        walked(ids775(), Way::In, horn_kind, &horn_wire(300, &horn(300))),
        encoded(&horn(native))
    );
    assert_eq!(
        walked(ids775(), Way::Out, horn_kind, &encoded(&horn(native))),
        horn_wire(300, &horn(300))
    );
    assert_eq!(
        walked(ids775(), Way::In, disc_kind, &encoded(&disc(300))),
        encoded(&disc(native))
    );

    let by_reference = Instrument {
        value: Holder::Reference(
            <azalea_registry::data::Instrument as azalea_registry::DataRegistry>::new_raw(3),
        ),
    };
    assert_eq!(
        walked(ids775(), Way::In, horn_kind, &encoded(&by_reference)),
        encoded(&by_reference)
    );
}

fn horn_wire(sound: i32, horn: &azalea_inventory::components::Instrument) -> Vec<u8> {
    let mut bytes = encoded(horn);
    let at = 1 + varint_len(sound + 1) + 8;
    assert_eq!(bytes.remove(at), 0);
    bytes
}

#[test]
fn a_774_lazy_reference_loses_and_regains_its_prefix() {
    use azalea_inventory::components::{Instrument, InstrumentData};
    use azalea_registry::Holder;

    let horn = Instrument {
        value: Holder::Direct(InstrumentData {
            sound_event: Holder::Reference(
                azalea_registry::builtin::SoundEvent::from_u32(3).unwrap(),
            ),
            use_duration: 7.0,
            range: 256.0,
            durability_damage: 0,
            description: "horn".into(),
        }),
    };
    assert_eq!(
        ids().to_native.map(IdSpace::SoundEvent, 3),
        Some(3),
        "below every sound run"
    );
    let kind = DataComponentKind::Instrument;
    let mut wire = vec![1];
    wire.extend(encoded(&horn));
    let wire = {
        let mut prefixed = vec![1];
        prefixed.extend(horn_wire(3, &horn));
        prefixed
    };
    assert_eq!(walked(ids(), Way::In, kind, &wire), encoded(&horn));
    assert_eq!(walked(ids(), Way::Out, kind, &encoded(&horn)), wire);

    let mut chicken = vec![1];
    write_varint(&mut chicken, 2);
    let out = translated(
        |r, out| payload(ids(), Way::In, DataComponentKind::ChickenVariant, r, out),
        &chicken,
    );
    let mut want = Vec::new();
    write_varint(&mut want, 2);
    assert_eq!(out, want);

    let mut key = vec![0];
    string(&mut key, "minecraft:ponder_goat_horn");
    assert!(
        nested(
            ids(),
            Way::In,
            kind,
            &mut Reader::new(&key),
            &mut Vec::new()
        )
        .is_none()
    );
}

fn registry_frame(registry: &str, keys: &[&str]) -> Box<[u8]> {
    let packet = ClientboundRegistryData {
        registry_id: Identifier::new(registry),
        entries: keys
            .iter()
            .map(|key| (Identifier::new(*key), None))
            .collect(),
    };
    let id = PacketTable::native()
        .id(
            Phase::Configuration,
            Direction::Clientbound,
            "registry_data",
        )
        .expect("registry_data");
    let mut frame = Vec::new();
    write_varint(&mut frame, id as i32);
    packet.azalea_write(&mut frame).unwrap();
    frame.into_boxed_slice()
}

fn key_form(key: &str) -> Vec<u8> {
    let mut wire = vec![0];
    string(&mut wire, key);
    wire
}

#[test]
fn a_774_lazy_reference_by_key_resolves_through_registry_data() {
    use azalea::connection::PacketTranslator as _;

    let mut translator = Translator::for_protocol(774).expect("a 774 hop");
    let frame = registry_frame(
        "minecraft:instrument",
        &[
            "minecraft:ponder_goat_horn",
            "minecraft:sing_goat_horn",
            "minecraft:seek_goat_horn",
        ],
    );
    assert_eq!(
        translator.inbound(ConnectionProtocol::Configuration, frame.clone()),
        frame
    );
    translator.inbound(
        ConnectionProtocol::Configuration,
        registry_frame(
            "minecraft:chicken_variant",
            &["minecraft:temperate", "minecraft:cold"],
        ),
    );
    let _scope = OrderScope::enter(&translator.order).expect("recorded");

    let mut holder = Vec::new();
    write_varint(&mut holder, 3);
    assert_eq!(
        walked(
            ids(),
            Way::In,
            DataComponentKind::Instrument,
            &key_form("seek_goat_horn")
        ),
        holder
    );

    let mut cold = Vec::new();
    write_varint(&mut cold, 1);
    let out = translated(
        |r, out| payload(ids(), Way::In, DataComponentKind::ChickenVariant, r, out),
        &key_form("minecraft:cold"),
    );
    assert_eq!(out, cold);

    for (kind, key) in [
        (DataComponentKind::Instrument, "minecraft:cold"),
        (DataComponentKind::Instrument, "minecraft:nope"),
        (
            DataComponentKind::JukeboxPlayable,
            "minecraft:seek_goat_horn",
        ),
    ] {
        let wire = key_form(key);
        assert!(
            nested(
                ids(),
                Way::In,
                kind,
                &mut Reader::new(&wire),
                &mut Vec::new()
            )
            .is_none()
        );
    }
}

#[test]
fn a_775_translator_records_nothing() {
    use azalea::connection::PacketTranslator as _;

    let mut translator = Translator::for_protocol(775).expect("a 775 hop");
    translator.inbound(
        ConnectionProtocol::Configuration,
        registry_frame("minecraft:instrument", &["minecraft:ponder_goat_horn"]),
    );
    assert!(translator.order.is_none());
    assert!(OrderScope::enter(&translator.order).is_none());
}

#[test]
fn a_failed_walk_reports_the_unmapped_id_and_the_trail() {
    let mut body = Vec::new();
    write_varint(&mut body, 5);
    write_varint(&mut body, ITEM_AT_THE_SEAM);
    write_varint(&mut body, 2);
    write_varint(&mut body, 0);
    let first_at = body.len();
    write_varint(&mut body, DataComponentKind::MaxStackSize.to_u32() as i32);
    write_varint(&mut body, 64);
    let bad_at = body.len();
    write_varint(&mut body, 9999);

    trail::reset();
    assert!(item_stack(ids(), &mut Reader::new(&body), &mut Vec::new()).is_none());
    let report = trail::report(&body);
    assert!(
        report.contains("wire DataComponentType id 9999 names nothing in 26.2"),
        "{report}"
    );
    assert!(
        report.contains(&format!("at byte {} of {}", body.len(), body.len())),
        "{report}"
    );
    assert!(
        report.contains(&format!("stack@0[item {ITEM_AT_THE_SEAM} x5]")),
        "{report}"
    );
    assert!(
        report.contains(&format!(
            "MaxStackSize({})@{first_at}[2b]",
            DataComponentKind::MaxStackSize.to_u32()
        )),
        "{report}"
    );
    assert!(
        report.contains(&format!("?(9999)@{bad_at}[unmapped]")),
        "{report}"
    );
    assert!(report.contains("bytes 0.."), "{report}");
}

#[test]
fn a_failed_walk_reports_the_decode_error_against_its_kind() {
    let mut body = Vec::new();
    write_varint(&mut body, 1);
    write_varint(&mut body, 1);
    write_varint(&mut body, 1);
    write_varint(&mut body, 0);
    write_varint(&mut body, DataComponentKind::Lore.to_u32() as i32);
    write_varint(&mut body, 1);
    body.push(0x7f);

    trail::reset();
    assert!(item_stack(ids(), &mut Reader::new(&body), &mut Vec::new()).is_none());
    let report = trail::report(&body);
    assert!(report.contains("Lore did not decode: "), "{report}");
    assert!(report.contains("[unfinished]"), "{report}");

    trail::reset();
    assert!(trail::reason().contains("the frame ended before the layout did"));
}

#[test]
fn a_component_past_the_seam_keeps_its_payload() {
    let native = DataComponentKind::MapId.to_u32() as i32;
    let wire = ids()
        .from_native
        .map(IdSpace::DataComponentType, native)
        .expect("26.2's map_id exists in 774");
    assert_ne!(wire, native, "pick a component that actually moved");

    let mut body = Vec::new();
    write_varint(&mut body, 1);
    write_varint(&mut body, 0);
    write_varint(&mut body, 1);
    write_varint(&mut body, 0);
    write_varint(&mut body, wire);
    write_varint(&mut body, 1234);

    let out = translated(|r, out| item_stack(ids(), r, out), &body);
    let mut r = Reader::new(&out);
    r.varint();
    r.varint();
    assert_eq!(r.count(), Some(1));
    assert_eq!(r.count(), Some(0));
    assert_eq!(r.varint(), Some(native), "the component moved");
    assert_eq!(r.varint(), Some(1234), "and its payload came with it");
    assert_eq!(r.remaining(), 0);
}

#[test]
fn entity_metadata_moves_serializer_ids_and_keeps_values() {
    let mut body = Vec::new();
    write_varint(&mut body, 77);
    body.push(0);
    write_varint(&mut body, 0);
    body.push(0x1F);
    body.push(9);
    write_varint(&mut body, COW_VARIANT_774);
    write_varint(&mut body, 3);
    body.push(0xFF);

    let out = entity_data(ids(), &body).expect("a whole packet");
    let mut r = Reader::new(&out);
    assert_eq!(r.varint(), Some(77));
    assert_eq!(r.u8(), Some(0));
    assert_eq!(r.varint(), Some(0));
    assert_eq!(r.u8(), Some(0x1F), "a byte value survived");
    assert_eq!(r.u8(), Some(9));
    assert_eq!(r.varint(), Some(COW_VARIANT_775), "the serializer moved");
    assert_eq!(r.varint(), Some(3), "and its value did not");
    assert_eq!(r.u8(), Some(0xFF));
    assert_eq!(r.remaining(), 0);
}

#[test]
fn a_stack_inside_metadata_is_translated_too() {
    let mut body = Vec::new();
    write_varint(&mut body, 5);
    body.push(2);
    write_varint(&mut body, SERIALIZER_ITEM_STACK);
    write_varint(&mut body, 1);
    write_varint(&mut body, ITEM_AT_THE_SEAM);
    write_varint(&mut body, 0);
    write_varint(&mut body, 0);
    body.push(0xFF);

    let out = entity_data(ids(), &body).unwrap();
    let mut r = Reader::new(&out);
    r.varint();
    r.u8();
    assert_eq!(r.varint(), Some(SERIALIZER_ITEM_STACK));
    assert_eq!(r.varint(), Some(1));
    assert_eq!(
        r.varint(),
        Some(ITEM_AT_THE_SEAM_NATIVE),
        "the held item moved"
    );
}

#[test]
fn a_stonecutter_result_becomes_a_template_under_the_moved_type() {
    let mut body = Vec::new();
    write_varint(&mut body, 0);
    write_varint(&mut body, 1);
    write_varint(&mut body, 2);
    write_varint(&mut body, 1);
    write_varint(&mut body, 3);
    write_varint(&mut body, 2);
    write_varint(&mut body, 3);
    write_varint(&mut body, 0);
    write_varint(&mut body, 0);

    let out = update_recipes(ids(), &body).expect("rewrites");
    let mut expected = Vec::new();
    write_varint(&mut expected, 0);
    write_varint(&mut expected, 1);
    write_varint(&mut expected, 2);
    write_varint(&mut expected, 1);
    write_varint(&mut expected, SLOT_DISPLAY_ITEM_STACK);
    write_varint(&mut expected, 3);
    write_varint(&mut expected, 2);
    write_varint(&mut expected, 0);
    write_varint(&mut expected, 0);
    assert_eq!(&*out, &expected[..]);
}

#[test]
fn slot_display_types_land_on_the_same_names() {
    use azalea_registry::builtin::SlotDisplay;
    let names = [
        "empty",
        "any_fuel",
        "item",
        "item_stack",
        "tag",
        "smithing_trim",
        "with_remainder",
        "composite",
    ];
    for (old, name) in names.iter().enumerate() {
        let native = SLOT_DISPLAY_TO_NATIVE[old] as u32;
        let kind = SlotDisplay::from_u32(native).expect("in range");
        assert_eq!(kind.to_str().trim_start_matches("minecraft:"), *name);
    }
}

#[test]
fn a_truncated_stack_or_metadata_does_not_rewrite() {
    assert!(entity_data(ids(), &[]).is_none());
    assert!(entity_data(ids(), &[0x01, 0x00]).is_none());
    let mut body = Vec::new();
    write_varint(&mut body, 1);
    assert!(item_stack(ids(), &mut Reader::new(&body), &mut Vec::new()).is_none());
}

#[test]
fn a_short_interact_does_not_rewrite() {
    assert!(interact(&[], true).is_none());
    let mut body = Vec::new();
    write_varint(&mut body, 7);
    write_varint(&mut body, 0);
    body.push(0x01);
    assert!(interact(&body, false).is_none());
}

#[test]
fn an_unrewritable_attack_is_dropped_rather_than_sent() {
    let h = hop();
    let mut frame = Vec::new();
    write_varint(&mut frame, native_serverbound("attack") as i32);
    assert!(
        h.outbound(ConnectionProtocol::Game, frame.into_boxed_slice())
            .is_empty()
    );
}

const PAYLOAD_774: [i32; 18] = [
    1, 2, 8, 14, 15, 16, 21, 29, 36, 38, 42, 46, 47, 48, 49, 103, 109, 113,
];
const PARTICLES_774: i32 = 115;

#[test]
fn a_particles_payload_shape_survives_the_remap() {
    for wire in 0..PARTICLES_774 {
        let native = ids()
            .to_native
            .map(IdSpace::ParticleType, wire)
            .unwrap_or_else(|| panic!("774 particle {wire} does not map"));
        let mut alone = Vec::new();
        write_varint(&mut alone, native);
        let mut cursor = std::io::Cursor::new(&alone[..]);
        let payload_free = azalea::entity::particle::Particle::azalea_read(&mut cursor).is_ok();
        assert_eq!(
            payload_free,
            !PAYLOAD_774.contains(&wire),
            "774 particle {wire} lands on 26.2's {native}, which has the other shape"
        );
    }
}

#[test]
fn without_the_remap_24_ids_would_change_shape() {
    let mismatched: Vec<i32> = (0..PARTICLES_774)
        .filter(|wire| {
            let mut alone = Vec::new();
            write_varint(&mut alone, *wire);
            let mut cursor = std::io::Cursor::new(&alone[..]);
            let payload_free = azalea::entity::particle::Particle::azalea_read(&mut cursor).is_ok();
            payload_free == PAYLOAD_774.contains(wire)
        })
        .collect();
    assert_eq!(
        mismatched,
        [
            7, 9, 10, 14, 16, 22, 23, 28, 29, 38, 42, 43, 45, 46, 47, 48, 53, 54, 55, 56, 103, 109,
            112, 113,
        ]
    );
}

#[test]
fn an_item_particle_is_a_template_on_both_wires() {
    use azalea_registry::builtin::ParticleKind;
    let native = ParticleKind::Item.to_u32() as i32;
    let run = |ids: &Ids, wire: &[i32]| {
        let mut body = Vec::new();
        write_varint(
            &mut body,
            ids.from_native.map(IdSpace::ParticleType, native).unwrap(),
        );
        for value in wire {
            write_varint(&mut body, *value);
        }
        let (mut r, mut out, mut probe) = (Reader::new(&body), Vec::new(), Vec::new());
        particle(ids, &mut r, &mut out, &mut probe).expect("a whole particle");
        assert_eq!(r.remaining(), 0);
        out
    };
    let item_775 = 1000;
    let moved = ids775().to_native.map(IdSpace::Item, item_775).unwrap();
    assert_ne!(moved, item_775, "an id past 26.2's first item insertion");
    let want = |item: i32| {
        let mut out = Vec::new();
        for value in [native, item, 1, 0, 0] {
            write_varint(&mut out, value);
        }
        out
    };
    assert_eq!(run(ids775(), &[item_775, 1, 0, 0]), want(moved));
    assert_eq!(
        run(ids(), &[1, ITEM_AT_THE_SEAM, 0, 0]),
        want(ITEM_AT_THE_SEAM_NATIVE)
    );
}

fn tag_display(kind: i32, holder_set: bool) -> Vec<u8> {
    let name = b"minecraft:planks";
    let mut out = Vec::new();
    write_varint(&mut out, kind);
    if holder_set {
        write_varint(&mut out, 0);
    }
    write_varint(&mut out, name.len() as i32);
    out.extend_from_slice(name);
    out
}

fn hops_with_tag_kind() -> [(&'static Ids, i32); 3] {
    [
        (ids(), 4),
        (ids775(), SLOT_DISPLAY_TAG),
        (&Hop::v776().ids, SLOT_DISPLAY_TAG),
    ]
}

#[test]
fn a_stonecutter_tag_display_becomes_a_holder_set() {
    for (ids, kind) in hops_with_tag_kind() {
        let body = |display: Vec<u8>| {
            let mut out = Vec::new();
            write_varint(&mut out, 0);
            write_varint(&mut out, 1);
            write_varint(&mut out, 0);
            write_varint(&mut out, 14);
            out.extend_from_slice(b"minecraft:logs");
            out.extend_from_slice(&display);
            out
        };
        let out = update_recipes(ids, &body(tag_display(kind, false)));
        assert_eq!(
            out.as_deref(),
            Some(&body(tag_display(SLOT_DISPLAY_TAG, true))[..])
        );
    }
}

#[test]
fn a_recipe_book_tag_display_becomes_a_holder_set() {
    for (ids, kind) in hops_with_tag_kind() {
        let body = |display: Vec<u8>| {
            let mut out = Vec::new();
            for value in [1, 7, 0, 1] {
                write_varint(&mut out, value);
            }
            out.extend_from_slice(&display);
            for value in [0, 0, 0, 3] {
                write_varint(&mut out, value);
            }
            out.extend_from_slice(&[0, 1, 0]);
            out
        };
        let out = recipe_book_add(ids, &body(tag_display(kind, false)));
        assert_eq!(
            out.as_deref(),
            Some(&body(tag_display(SLOT_DISPLAY_TAG, true))[..])
        );
    }
}

#[test]
fn a_ghost_recipe_tag_display_becomes_a_holder_set() {
    for (ids, kind) in hops_with_tag_kind() {
        let body = |display: Vec<u8>| {
            let mut out = Vec::new();
            write_varint(&mut out, 3);
            write_varint(&mut out, 3);
            out.extend_from_slice(&display);
            write_varint(&mut out, 0);
            write_varint(&mut out, 0);
            out
        };
        let out = place_ghost_recipe(ids, &body(tag_display(kind, false)));
        assert_eq!(
            out.as_deref(),
            Some(&body(tag_display(SLOT_DISPLAY_TAG, true))[..])
        );
    }
}

#[test]
fn a_ghost_recipe_moves_its_slot_displays() {
    let item_775 = 1000;
    let moved = ids775().to_native.map(IdSpace::Item, item_775).unwrap();
    let body = |item: i32| {
        let mut out = Vec::new();
        for value in [3, 3] {
            write_varint(&mut out, value);
        }
        for _ in 0..3 {
            write_varint(&mut out, SLOT_DISPLAY_ITEM);
            write_varint(&mut out, item);
        }
        out
    };
    assert_eq!(
        place_ghost_recipe(ids775(), &body(item_775)).as_deref(),
        Some(&body(moved)[..])
    );
    assert!(
        place_ghost_recipe(ids775(), &[3, 9]).is_none(),
        "no such display"
    );
}

#[test]
fn a_block_particle_moves_its_id_and_its_state() {
    let mut body = Vec::new();
    write_varint(&mut body, 109);
    write_varint(&mut body, SECOND_RUN);

    let mut r = Reader::new(&body);
    let mut out = Vec::new();
    particle(ids(), &mut r, &mut out, &mut Vec::new()).expect("a whole particle");
    assert_eq!(r.remaining(), 0);

    let mut r = Reader::new(&out);
    assert_eq!(
        r.varint(),
        Some(DUST_PILLAR_NATIVE),
        "dust_pillar moved by both inserts"
    );
    assert_eq!(r.varint(), Some(moved(SECOND_RUN)));
    assert_eq!(r.remaining(), 0);
}

#[test]
fn a_measured_particle_keeps_its_payload() {
    let mut body = Vec::new();
    write_varint(&mut body, 103);
    write_varint(&mut body, 40);

    let mut r = Reader::new(&body);
    let mut out = Vec::new();
    particle(ids(), &mut r, &mut out, &mut Vec::new()).unwrap();
    assert_eq!(r.remaining(), 0, "the delay was consumed");

    let mut r = Reader::new(&out);
    assert_eq!(r.varint(), Some(115), "26.3's shriek");
    assert_eq!(r.varint(), Some(40));
}

#[test]
fn a_payload_free_particle_is_its_id_alone() {
    let mut body = Vec::new();
    write_varint(&mut body, 3);
    body.extend_from_slice(&[0xAA, 0xBB]);

    let mut r = Reader::new(&body);
    let mut out = Vec::new();
    particle(ids(), &mut r, &mut out, &mut Vec::new()).unwrap();
    assert_eq!(out, [3], "only the id");
    assert_eq!(r.rest(), [0xAA, 0xBB], "and nothing after it was taken");
}

#[test]
fn level_particles_keeps_its_header() {
    let mut body = vec![1, 0];
    body.extend_from_slice(&[0u8; 3 * 8]);
    body.extend_from_slice(&[0u8; 3 * 4]);
    body.extend_from_slice(&2.5f32.to_be_bytes());
    body.extend_from_slice(&7i32.to_be_bytes());
    write_varint(&mut body, 109);
    write_varint(&mut body, FIRST_RUN);

    let out = level_particles(ids(), &body).expect("a whole packet");
    let mut r = Reader::new(&out);
    assert_eq!(r.varint(), Some(DUST_PILLAR_NATIVE));
    assert_eq!(r.varint(), Some(moved(FIRST_RUN)));
    assert_eq!(r.take(2 + 3 * 8 + 3 * 4), Some(&body[..2 + 3 * 8 + 3 * 4]));
    for _ in 0..3 {
        assert_eq!(r.take(4), Some(&2.5f32.to_be_bytes()[..]));
    }
    assert_eq!(r.varint(), Some(7));
    assert_eq!(r.varint(), Some(0));
    assert_eq!(r.remaining(), 0);
}

const SOUND_774: i32 = 280;
const DUST_PILLAR_NATIVE: i32 = 121;

#[test]
fn a_sound_moves_through_the_holder() {
    let native = ids()
        .to_native
        .map(IdSpace::SoundEvent, SOUND_774)
        .expect("774 sound 280 exists in 26.2");
    assert_ne!(native, SOUND_774, "pick a sound that actually moved");

    let mut body = Vec::new();
    write_varint(&mut body, SOUND_774 + 1);
    body.extend_from_slice(&[0xAA; 4]);

    let out = sound(ids(), &body).expect("a whole packet");
    let mut r = Reader::new(&out);
    assert_eq!(
        r.varint(),
        Some(native + 1),
        "the holder is id + 1, not the id"
    );
    assert_eq!(r.rest(), [0xAA; 4], "the rest of the packet is copied");
}

#[test]
fn an_inline_sound_is_passed_through() {
    let mut body = Vec::new();
    write_varint(&mut body, 0);
    write_varint(&mut body, 3);
    body.extend_from_slice(b"a:b");
    body.push(1);
    body.extend_from_slice(&1f32.to_be_bytes());
    body.push(0x77);

    let out = sound(ids(), &body).expect("a whole packet");
    assert_eq!(&*out, &body[..], "an inline sound is copied verbatim");
}

#[test]
fn explode_moves_its_particle_its_sound_and_every_weighted_one() {
    let mut body = Vec::new();
    body.extend_from_slice(&[0u8; 3 * 8]);
    body.extend_from_slice(&2f32.to_be_bytes());
    body.extend_from_slice(&5i32.to_be_bytes());
    body.push(0);
    write_varint(&mut body, 109);
    write_varint(&mut body, FIRST_RUN);
    write_varint(&mut body, SOUND_774 + 1);
    write_varint(&mut body, 1);
    write_varint(&mut body, 3);
    body.extend_from_slice(&[0u8; 8]);
    write_varint(&mut body, 4);

    let out = explode(ids(), &body).expect("a whole packet");
    let mut r = Reader::new(&out);
    assert_eq!(r.take(3 * 8 + 4 + 4), Some(&body[..32]));
    assert_eq!(r.u8(), Some(0));
    assert_eq!(r.varint(), Some(DUST_PILLAR_NATIVE));
    assert_eq!(r.varint(), Some(moved(FIRST_RUN)));
    assert_eq!(r.varint(), Some(293 + 1));
    assert_eq!(r.count(), Some(1));
    assert_eq!(r.varint(), Some(3), "below the seam, so unmoved");
    assert_eq!(r.take(8), Some(&[0u8; 8][..]));
    assert_eq!(r.varint(), Some(4));
    assert_eq!(r.u8(), Some(1), "26.3's playSound, always on for 26.2");
    assert_eq!(r.remaining(), 0);
}

#[test]
fn the_serializers_with_ids_are_where_we_think() {
    use azalea::entity::EntityDataValue as V;
    let read = |serializer: i32, payload: &[u8]| {
        let mut probe = Vec::new();
        write_varint(&mut probe, serializer);
        probe.extend_from_slice(payload);
        let mut cursor = std::io::Cursor::new(&probe[..]);
        V::azalea_read(&mut cursor)
    };
    let mut state = Vec::new();
    write_varint(&mut state, 1);
    assert!(matches!(
        read(SERIALIZER_BLOCK_STATE, &state),
        Ok(V::BlockState(_))
    ));
    assert!(matches!(
        read(SERIALIZER_OPTIONAL_BLOCK_STATE, &state),
        Ok(V::OptionalBlockState(_))
    ));
    assert!(matches!(
        read(SERIALIZER_PARTICLE, &[3]),
        Ok(V::Particle(_))
    ));
    assert!(matches!(
        read(SERIALIZER_PARTICLES, &[0]),
        Ok(V::Particles(_))
    ));
}

#[test]
fn metadata_moves_block_states_and_particles() {
    let mut body = Vec::new();
    write_varint(&mut body, 4);
    body.push(0);
    write_varint(&mut body, SERIALIZER_BLOCK_STATE);
    write_varint(&mut body, LAST_RUN);
    body.push(1);
    write_varint(&mut body, SERIALIZER_PARTICLES);
    write_varint(&mut body, 1);
    write_varint(&mut body, 109);
    write_varint(&mut body, FIRST_RUN);
    body.push(0xFF);

    let out = entity_data(ids(), &body).expect("a whole packet");
    let mut r = Reader::new(&out);
    r.varint();
    r.u8();
    assert_eq!(r.varint(), Some(SERIALIZER_BLOCK_STATE));
    assert_eq!(r.varint(), Some(moved(LAST_RUN)));
    r.u8();
    assert_eq!(r.varint(), Some(SERIALIZER_PARTICLES));
    assert_eq!(r.count(), Some(1));
    assert_eq!(r.varint(), Some(DUST_PILLAR_NATIVE));
    assert_eq!(r.varint(), Some(moved(FIRST_RUN)));
    assert_eq!(r.u8(), Some(0xFF));
    assert_eq!(r.remaining(), 0);
}

#[test]
fn a_block_event_moves_the_block_and_not_the_position() {
    let mut body = vec![0u8; 8];
    body[7] = 0x11;
    body.push(1);
    body.push(2);
    write_varint(&mut body, 500);

    let out = block_event(ids(), &body).unwrap();
    let mut r = Reader::new(&out);
    assert_eq!(r.take(10), Some(&body[..10]));
    assert_eq!(r.varint(), Some(555), "past every inserted block");
    assert_eq!(r.remaining(), 0);
}

#[test]
fn award_stats_moves_blocks_and_items_by_their_own_tables() {
    let mut body = Vec::new();
    write_varint(&mut body, 3);
    write_varint(&mut body, STAT_MINED);
    write_varint(&mut body, 500);
    write_varint(&mut body, 7);
    write_varint(&mut body, STAT_DROPPED);
    write_varint(&mut body, ITEM_AT_THE_SEAM);
    write_varint(&mut body, 8);
    write_varint(&mut body, STAT_KILLED);
    write_varint(&mut body, 40);
    write_varint(&mut body, 9);

    let out = award_stats(ids(), &body).unwrap();
    let mut r = Reader::new(&out);
    assert_eq!(r.count(), Some(3));
    assert_eq!(
        (r.varint(), r.varint(), r.varint()),
        (Some(0), Some(502), Some(7))
    );
    assert_eq!(
        (r.varint(), r.varint(), r.varint()),
        (Some(5), Some(ITEM_AT_THE_SEAM_NATIVE), Some(8))
    );
    assert_eq!(
        (r.varint(), r.varint(), r.varint()),
        (Some(6), Some(41), Some(9)),
        "below `sulfur_cube`, but 26.3 inserted one lower still"
    );
}

fn add_entity_bytes(kind: i32, data: i32) -> Vec<u8> {
    let mut body = Vec::new();
    write_varint(&mut body, 11);
    body.extend_from_slice(&[0u8; 16]);
    write_varint(&mut body, kind);
    body.extend_from_slice(&[0u8; 3 * 8]);
    body.push(0);
    body.extend_from_slice(&[0u8; 3]);
    write_varint(&mut body, data);
    body
}

#[test]
fn a_falling_block_moves_its_state_and_nothing_else_does() {
    let falling = EntityKind::FallingBlock.to_u32() as i32;
    let out = add_entity(ids(), &add_entity_bytes(falling, LAST_RUN)).expect("a falling block");
    let mut r = Reader::new(&out);
    r.varint();
    r.take(16);
    assert_eq!(r.varint(), Some(falling));
    r.take(3 * 8 + 1 + 3);
    assert_eq!(r.varint(), Some(moved(LAST_RUN)));

    let arrow = EntityKind::Arrow.to_u32() as i32;
    let body = add_entity_bytes(arrow, LAST_RUN);
    assert_eq!(
        add_entity(ids(), &body).as_deref(),
        Some(&body[..]),
        "only a falling block reads that field as a state"
    );
}

#[test]
fn the_two_block_breaking_level_events_move_their_data() {
    for kind in [LEVEL_EVENT_DESTROY_BLOCK, LEVEL_EVENT_BRUSH_COMPLETE] {
        let mut body = Vec::new();
        body.extend_from_slice(&kind.to_be_bytes());
        body.extend_from_slice(&[0u8; 8]);
        body.extend_from_slice(&FIRST_RUN.to_be_bytes());
        body.push(1);

        let out = level_event(ids(), &body).unwrap_or_else(|| panic!("event {kind}"));
        let mut r = Reader::new(&out);
        assert_eq!(r.take(4 + 8), Some(&body[..12]));
        assert_eq!(
            i32::from_be_bytes(r.take(4).unwrap().try_into().unwrap()),
            moved(FIRST_RUN)
        );
        assert_eq!(r.u8(), Some(1));
    }
    let mut body = Vec::new();
    body.extend_from_slice(&2013u32.to_be_bytes());
    body.extend_from_slice(&[0u8; 8]);
    body.extend_from_slice(&30i32.to_be_bytes());
    body.push(0);
    assert_eq!(level_event(ids(), &body).as_deref(), Some(&body[..]));
}

#[test]
fn a_hashed_stack_moves_its_ids_backwards() {
    let mut body = vec![1];
    write_varint(&mut body, ITEM_AT_THE_SEAM_NATIVE);
    write_varint(&mut body, 2);
    write_varint(&mut body, 1);
    write_varint(&mut body, COMPONENT_AT_THE_SEAM + 1);
    body.extend_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
    write_varint(&mut body, 1);
    write_varint(&mut body, COMPONENT_AT_THE_SEAM + 3);

    let mut r = Reader::new(&body);
    let mut out = Vec::new();
    assert_eq!(hashed_stack(ids(), &mut r, &mut out), Some(true));
    assert_eq!(r.remaining(), 0);

    let mut r = Reader::new(&out);
    assert_eq!(r.u8(), Some(1));
    assert_eq!(r.varint(), Some(ITEM_AT_THE_SEAM));
    assert_eq!(r.varint(), Some(2), "the count is not an id");
    assert_eq!(r.count(), Some(1));
    assert_eq!(r.varint(), Some(COMPONENT_AT_THE_SEAM));
    assert_eq!(r.take(4), Some(&[0xDE, 0xAD, 0xBE, 0xEF][..]));
    assert_eq!(r.count(), Some(1));
    assert_eq!(r.varint(), Some(COMPONENT_AT_THE_SEAM + 1));
}

#[test]
fn a_hashed_stack_from_azaleas_writer_walks_whole() {
    use azalea::protocol::packets::game::s_container_click::{HashedPatchMap, HashedStack};
    let stack = HashedStack(Some(
        azalea::protocol::packets::game::s_container_click::HashedActualItem {
            kind: azalea_registry::builtin::ItemKind::Stone,
            count: 1,
            components: HashedPatchMap {
                added_components: vec![
                    (DataComponentKind::CustomName, Default::default()),
                    (DataComponentKind::Lore, Default::default()),
                ],
                removed_components: vec![DataComponentKind::Food],
            },
            modded_kind: None,
        },
    ));
    let mut body = Vec::new();
    stack.azalea_write(&mut body).unwrap();
    let mut r = Reader::new(&body);
    assert_eq!(hashed_stack(ids(), &mut r, &mut Vec::new()), Some(true));
    assert_eq!(r.remaining(), 0);
}

#[test]
fn a_775_only_item_empties_the_desync_check_rather_than_the_frame() {
    const GOLDEN_DANDELION: i32 = 299;
    assert_eq!(
        ids().from_native.map(IdSpace::Item, GOLDEN_DANDELION),
        None,
        "775 inserted this one, so 774 has nothing to call it"
    );

    let mut body = Vec::new();
    write_varint(&mut body, 1);
    write_varint(&mut body, 2);
    body.extend_from_slice(&3i16.to_be_bytes());
    body.push(0);
    write_varint(&mut body, 0);
    write_varint(&mut body, 1);
    body.extend_from_slice(&4u16.to_be_bytes());
    body.push(1);
    write_varint(&mut body, GOLDEN_DANDELION);
    write_varint(&mut body, 1);
    write_varint(&mut body, 0);
    write_varint(&mut body, 0);
    body.push(0);

    let out = container_click(ids(), &body).expect("the click still goes out");
    let mut r = Reader::new(&out);
    assert_eq!((r.varint(), r.varint()), (Some(1), Some(2)));
    r.take(3);
    r.varint();
    assert_eq!(r.count(), Some(0), "the map was emptied, not the frame");
    assert_eq!(r.u8(), Some(0), "the cursor was empty already");
    assert_eq!(r.remaining(), 0);
}

#[test]
fn a_creative_slot_moves_its_item_and_copies_delimited_payloads() {
    let mut body = 9u16.to_be_bytes().to_vec();
    write_varint(&mut body, 1);
    write_varint(&mut body, ITEM_AT_THE_SEAM_NATIVE);
    write_varint(&mut body, 1);
    write_varint(&mut body, 0);
    write_varint(&mut body, COMPONENT_AT_THE_SEAM_NATIVE);
    write_varint(&mut body, 3);
    body.extend_from_slice(&[1, 2, 3]);

    let out = creative_slot(ids(), &body).expect("a whole stack");
    let mut r = Reader::new(&out);
    assert_eq!(r.take(2), Some(&9u16.to_be_bytes()[..]));
    assert_eq!(r.varint(), Some(1));
    assert_eq!(r.varint(), Some(ITEM_AT_THE_SEAM));
    assert_eq!((r.count(), r.count()), (Some(1), Some(0)));
    assert_eq!(r.varint(), Some(COMPONENT_AT_THE_SEAM));
    assert_eq!(r.count(), Some(3), "the payload keeps its own length");
    assert_eq!(r.take(3), Some(&[1, 2, 3][..]));
    assert_eq!(r.remaining(), 0);
}

const MODDED_774: i32 = 1505 + 7;
const MODDED_NATIVE: i32 = 1658 + 7;

#[test]
fn a_modded_stack_comes_in_past_the_end_and_the_walk_goes_on() {
    let mut body = Vec::new();
    write_varint(&mut body, 1);
    write_varint(&mut body, 2);
    write_varint(&mut body, 2);
    for item in [MODDED_774, ITEM_AT_THE_SEAM] {
        write_varint(&mut body, 1);
        write_varint(&mut body, item);
        write_varint(&mut body, 0);
        write_varint(&mut body, 0);
    }
    write_varint(&mut body, 0);

    let out = container_set_content(ids(), &body).expect("the walk does not stop");
    let mut r = Reader::new(&out);
    assert_eq!(
        (r.varint(), r.varint(), r.count()),
        (Some(1), Some(2), Some(2))
    );
    for item in [MODDED_NATIVE, ITEM_AT_THE_SEAM_NATIVE] {
        assert_eq!(r.varint(), Some(1));
        assert_eq!(r.varint(), Some(item));
        assert_eq!((r.count(), r.count()), (Some(0), Some(0)));
    }
    assert_eq!(r.varint(), Some(0));
    assert_eq!(r.remaining(), 0);
}

#[test]
fn a_creative_slot_sends_a_modded_item_back_as_itself() {
    let mut body = 9u16.to_be_bytes().to_vec();
    write_varint(&mut body, 1);
    write_varint(&mut body, MODDED_NATIVE);
    write_varint(&mut body, 0);
    write_varint(&mut body, 0);

    let out = creative_slot(ids(), &body).expect("a whole stack");
    let mut r = Reader::new(&out);
    assert_eq!(r.take(2), Some(&9u16.to_be_bytes()[..]));
    assert_eq!(r.varint(), Some(1), "not cleared");
    assert_eq!(r.varint(), Some(MODDED_774));
    assert_eq!((r.count(), r.count()), (Some(0), Some(0)));
    assert_eq!(r.remaining(), 0);
}

#[test]
fn a_hashed_modded_stack_maps_back() {
    let mut body = vec![1];
    write_varint(&mut body, MODDED_NATIVE);
    write_varint(&mut body, 1);
    write_varint(&mut body, 0);
    write_varint(&mut body, 0);

    let mut r = Reader::new(&body);
    let mut out = Vec::new();
    assert_eq!(hashed_stack(ids(), &mut r, &mut out), Some(true));
    let mut r = Reader::new(&out);
    assert_eq!(r.u8(), Some(1));
    assert_eq!(r.varint(), Some(MODDED_774));
}

fn container_ids() -> (i32, i32) {
    let native = DataComponentKind::Container.to_u32() as i32;
    let wire = ids()
        .from_native
        .map(IdSpace::DataComponentType, native)
        .expect("774 has container");
    (native, wire)
}

#[test]
fn a_shulker_box_becomes_optional_templates_and_keeps_what_follows_aligned() {
    let (native, wire) = container_ids();
    let mut body = Vec::new();
    for v in [
        1,
        5,
        1,
        0,
        wire,
        2,
        0,
        3,
        ITEM_AT_THE_SEAM,
        0,
        1,
        COMPONENT_AT_THE_SEAM,
    ] {
        write_varint(&mut body, v);
    }
    for v in [1, 7, 0, 0] {
        write_varint(&mut body, v);
    }

    let out = translated(
        |r, out| {
            item_stack(ids(), r, out)?;
            item_stack(ids(), r, out)
        },
        &body,
    );
    let mut expected = Vec::new();
    for v in [
        1,
        5,
        1,
        0,
        native,
        2,
        0,
        1,
        ITEM_AT_THE_SEAM_NATIVE,
        3,
        0,
        1,
        COMPONENT_AT_THE_SEAM + 1,
        1,
        7,
        0,
        0,
    ] {
        write_varint(&mut expected, v);
    }
    assert_eq!(out, expected);
}

#[test]
fn a_creative_shulker_box_goes_out_in_774s_layout() {
    let (native, wire) = container_ids();
    let mut payload = Vec::new();
    for v in [1, 1, ITEM_AT_THE_SEAM_NATIVE, 3, 0, 0] {
        write_varint(&mut payload, v);
    }
    let mut body = 9u16.to_be_bytes().to_vec();
    for v in [1, 5, 1, 0, native, payload.len() as i32] {
        write_varint(&mut body, v);
    }
    body.extend_from_slice(&payload);

    let out = creative_slot(ids(), &body).expect("a whole stack");
    let mut expected = 9u16.to_be_bytes().to_vec();
    let mut wire_payload = Vec::new();
    for v in [1, 3, ITEM_AT_THE_SEAM, 0, 0] {
        write_varint(&mut wire_payload, v);
    }
    for v in [1, 5, 1, 0, wire, wire_payload.len() as i32] {
        write_varint(&mut expected, v);
    }
    expected.extend_from_slice(&wire_payload);
    assert_eq!(out.as_ref(), &expected[..]);
}

#[test]
fn a_creative_damage_type_goes_out_behind_its_prefix() {
    let native = DataComponentKind::DamageType.to_u32() as i32;
    let wire = ids()
        .from_native
        .map(IdSpace::DataComponentType, native)
        .expect("774 has damage_type");
    let mut body = 9u16.to_be_bytes().to_vec();
    for v in [1, 5, 1, 0, native, 1, 7] {
        write_varint(&mut body, v);
    }

    let out = creative_slot(ids(), &body).expect("a whole stack");
    let mut expected = 9u16.to_be_bytes().to_vec();
    for v in [1, 5, 1, 0, wire, 2] {
        write_varint(&mut expected, v);
    }
    expected.extend_from_slice(&[1, 7]);
    assert_eq!(out.as_ref(), &expected[..]);
}

#[test]
fn a_creative_slot_of_a_26_2_only_item_is_cleared() {
    let mut body = 9u16.to_be_bytes().to_vec();
    write_varint(&mut body, 1);
    write_varint(&mut body, 26);
    write_varint(&mut body, 0);
    write_varint(&mut body, 0);

    let out = creative_slot(ids(), &body).expect("the slot is still set");
    let mut r = Reader::new(&out);
    assert_eq!(r.take(2), Some(&9u16.to_be_bytes()[..]));
    assert_eq!(r.varint(), Some(0), "an empty stack is a zero count");
    assert_eq!(r.remaining(), 0);
}

fn string(out: &mut Vec<u8>, s: &str) {
    write_varint(out, s.len() as i32);
    out.extend_from_slice(s.as_bytes());
}

fn profile_bytes() -> Vec<u8> {
    let mut body = 7u128.to_be_bytes().to_vec();
    string(&mut body, "Steve");
    write_varint(&mut body, 1);
    string(&mut body, "textures");
    string(&mut body, "e30=");
    body.push(1);
    string(&mut body, "c2ln");
    body
}

#[test]
fn login_finished_gains_a_nil_session_id() {
    let body = profile_bytes();
    let out = login_finished(ids775(), &body).expect("a whole profile");
    assert_eq!(&out[..body.len()], &body[..]);
    assert_eq!(&out[body.len()..], &[0u8; 16]);

    let mut cursor = std::io::Cursor::new(&out[..]);
    let packet =
        azalea_protocol::packets::login::ClientboundLoginFinished::azalea_read(&mut cursor)
            .expect("decodes as 26.2");
    assert_eq!(cursor.position() as usize, out.len());
    assert!(packet.session_id.is_nil());
    assert_eq!(packet.game_profile.name, "Steve");

    assert_eq!(login_finished(ids775(), &out).as_deref(), Some(&out[..]));
    assert!(login_finished(ids775(), &out[..out.len() - 1]).is_none());
}

#[test]
fn the_login_phase_rewrites_login_finished() {
    let id = PacketTable::native()
        .id(Phase::Login, Direction::Clientbound, "login_finished")
        .expect("26.2 has login_finished");
    let body = profile_bytes();
    for h in [hop(), hop775()] {
        let out = h.inbound(ConnectionProtocol::Login, framed(id, &body));
        let mut want = framed(id, &body).into_vec();
        want.extend_from_slice(&[0; 16]);
        assert_eq!(&*out, &want[..]);
    }
}

fn login_head() -> Vec<u8> {
    let mut body = 42i32.to_be_bytes().to_vec();
    body.push(0);
    write_varint(&mut body, 1);
    string(&mut body, "minecraft:overworld");
    write_varint(&mut body, 20);
    write_varint(&mut body, 10);
    write_varint(&mut body, 8);
    body.extend_from_slice(&[0, 1, 0]);
    write_varint(&mut body, 0);
    string(&mut body, "minecraft:overworld");
    body.extend_from_slice(&123i64.to_be_bytes());
    body.push(0);
    body.push(0xFF);
    body.extend_from_slice(&[0, 0]);
    body.push(1);
    string(&mut body, "minecraft:the_nether");
    body.extend_from_slice(&5u64.to_be_bytes());
    write_varint(&mut body, 0);
    write_varint(&mut body, 63);
    body
}

#[test]
fn login_gains_online_mode_before_secure_chat() {
    let head = login_head();
    let mut body = head.clone();
    body.push(1);
    let out = login(ids775(), &body).expect("a whole login");
    assert_eq!(&out[..head.len()], &head[..]);
    assert_eq!(&out[head.len()..], &[ONLINE_MODE, 1]);

    let at = out
        .iter()
        .rposition(|&b| b == 0xFF)
        .expect("the previous game type");
    let out = login_777(ids775(), &out).expect("a whole 26.2 login");
    assert_eq!(out[at], 0);
    let mut cursor = std::io::Cursor::new(&out[..]);
    let packet =
        azalea_protocol::packets::game::c_login::ClientboundLogin::azalea_read(&mut cursor)
            .expect("decodes as 26.3");
    assert_eq!(cursor.position() as usize, out.len());
    assert!(!packet.online_mode);
    assert!(
        packet.enforces_secure_chat,
        "the old last byte is still last"
    );
    assert_eq!(packet.common.sea_level, 63);

    assert!(login(ids775(), &head).is_none());
    let mut long = body.clone();
    long.push(0);
    assert!(login(ids775(), &long).is_none());
}

struct Team {
    name: Vec<u8>,
    display: Vec<u8>,
    prefix: Vec<u8>,
    suffix: Vec<u8>,
    players: Vec<u8>,
}

fn team() -> Team {
    let text = |out: &mut Vec<u8>, extra: &[u8], value: &[u8]| {
        out.push(10);
        out.extend_from_slice(extra);
        out.extend_from_slice(&[8, 0, 4]);
        out.extend_from_slice(b"text");
        out.extend_from_slice(&(value.len() as u16).to_be_bytes());
        out.extend_from_slice(value);
        out.push(0);
    };
    let mut name = Vec::new();
    string(&mut name, "a818536d2b44");
    let mut display = Vec::new();
    text(
        &mut display,
        &[
            8, 0, 5, b'c', b'o', b'l', b'o', b'r', 0, 5, b'w', b'h', b'i', b't', b'e',
        ],
        b"a818536d2b44",
    );
    let mut prefix = Vec::new();
    text(&mut prefix, &[], "\u{a7}a[VIP\u{a7}6+\u{a7}a] ".as_bytes());
    let mut suffix = Vec::new();
    text(&mut suffix, &[], b"");
    let mut players = Vec::new();
    write_varint(&mut players, 3);
    for player in ["HamaKiller", "Zxy1oN", "tamalesfam"] {
        string(&mut players, player);
    }
    Team {
        name,
        display,
        prefix,
        suffix,
        players,
    }
}

fn team_775(t: &Team, method: u8, color: i32) -> Vec<u8> {
    let mut body = t.name.clone();
    body.push(method);
    body.extend_from_slice(&t.display);
    body.extend_from_slice(&[3, 0, 1]);
    write_varint(&mut body, color);
    body.extend_from_slice(&t.prefix);
    body.extend_from_slice(&t.suffix);
    body.extend_from_slice(&t.players);
    body
}

#[test]
fn a_team_is_reordered_and_its_colour_becomes_optional() {
    let t = team();
    let out = set_player_team(ids775(), &team_775(&t, 0, 10)).expect("a whole team");
    let mut want = t.name.clone();
    want.push(0);
    want.extend_from_slice(&t.display);
    want.extend_from_slice(&t.prefix);
    want.extend_from_slice(&t.suffix);
    want.extend_from_slice(&[0, 1, 1, 10, 3]);
    want.extend_from_slice(&t.players);
    assert_eq!(&*out, &want[..]);

    let mut cursor = std::io::Cursor::new(&out[..]);
    let packet =
        azalea_protocol::packets::game::c_set_player_team::ClientboundSetPlayerTeam::azalea_read(
            &mut cursor,
        )
        .expect("decodes as 26.2");
    assert_eq!(cursor.position() as usize, out.len());
    let azalea_protocol::packets::game::c_set_player_team::Method::Add((parameters, players)) =
        packet.method
    else {
        panic!("method 0 is add");
    };
    assert_eq!(format!("{:?}", parameters.color), "Some(Green)");
    assert_eq!(parameters.options, 3);
    assert_eq!(players.len(), 3);
}

#[test]
fn a_team_without_a_colour_and_the_other_methods() {
    let t = team();
    let mut change = team_775(&t, 2, 21);
    change.truncate(change.len() - t.players.len());
    let out = set_player_team(ids775(), &change).expect("a whole change");
    let mut want = t.name.clone();
    want.push(2);
    want.extend_from_slice(&t.display);
    want.extend_from_slice(&t.prefix);
    want.extend_from_slice(&t.suffix);
    want.extend_from_slice(&[0, 1, 0, 3]);
    assert_eq!(&*out, &want[..]);

    let mut join = t.name.clone();
    join.push(3);
    join.extend_from_slice(&t.players);
    assert_eq!(set_player_team(ids775(), &join).as_deref(), Some(&join[..]));
}

#[test]
fn a_spectator_action_goes_out_as_spectate_entity() {
    let id = native_serverbound("spectator_action");
    let wire = PacketTable::v26_1_1()
        .id(Phase::Game, Direction::Serverbound, "spectate_entity")
        .expect("26.1.1 has spectate_entity");

    let out = hop775().outbound(ConnectionProtocol::Game, framed(id, &[43]));
    assert_eq!(&*out, &framed(wire, &[42])[..], "entity 42, sent as itself");

    let mut big = Vec::new();
    write_varint(&mut big, 300 + 1);
    let mut want = Vec::new();
    write_varint(&mut want, 300);
    let out = hop775().outbound(ConnectionProtocol::Game, framed(id, &big));
    assert_eq!(&*out, &framed(wire, &want)[..]);

    assert!(
        hop775()
            .outbound(ConnectionProtocol::Game, framed(id, &[0]))
            .is_empty()
    );
}

#[test]
fn a_774_spectate_is_an_attack_on_the_target() {
    use azalea::connection::PacketTranslator as _;
    let mut t = Translator::for_protocol(774).unwrap();
    let _ = t.outbound(
        ConnectionProtocol::Game,
        framed(native_serverbound("player_input"), &[INPUT_SHIFT]),
    );
    let mut want = Vec::new();
    write_varint(&mut want, 42);
    write_varint(&mut want, ACTION_ATTACK);
    want.push(1);
    assert_eq!(sent_774(&mut t, "spectator_action", &[43]), want);
    assert!(
        t.outbound(
            ConnectionProtocol::Game,
            framed(native_serverbound("spectator_action"), &[0])
        )
        .is_empty()
    );
}

#[test]
fn a_gamerule_request_is_not_sent_to_774() {
    let id = native_serverbound("client_command");
    let wire = PacketTable::v1_21_11()
        .id(Phase::Game, Direction::Serverbound, "client_command")
        .expect("1.21.11 has client_command");
    for action in [0, 1] {
        assert_eq!(
            &*hop().outbound(ConnectionProtocol::Game, framed(id, &[action])),
            &*framed(wire, &[action])
        );
    }
    assert!(
        hop()
            .outbound(ConnectionProtocol::Game, framed(id, &[2]))
            .is_empty()
    );
    assert_eq!(
        &*hop775().outbound(ConnectionProtocol::Game, framed(id, &[2])),
        &*framed(id, &[2])
    );
}

#[test]
fn attributes_move_and_their_modifiers_are_copied() {
    let mut body = Vec::new();
    write_varint(&mut body, 5);
    write_varint(&mut body, 2);
    write_varint(&mut body, 0);
    body.extend_from_slice(&2f64.to_be_bytes());
    write_varint(&mut body, 1);
    string(&mut body, "minecraft:test");
    body.extend_from_slice(&1.5f64.to_be_bytes());
    write_varint(&mut body, 2);
    write_varint(&mut body, 14);
    body.extend_from_slice(&0.08f64.to_be_bytes());
    write_varint(&mut body, 0);

    let mut want = body.clone();
    want[2] = 1;
    let gravity_at = want.len() - 1 - 8 - 1;
    assert_eq!(want[gravity_at], 14);
    want[gravity_at] = 18;

    for ids in [ids(), ids775()] {
        assert_eq!(update_attributes(ids, &body).as_deref(), Some(&want[..]));
    }
    assert!(update_attributes(ids775(), &body[..body.len() - 1]).is_none());
}

#[test]
fn a_block_entity_update_moves_its_type_and_a_beds_goes_nowhere() {
    use azalea_registry::builtin::BlockEntityKind;
    assert!(!BlockEntityKind::is_valid_id(NO_BLOCK_ENTITY_TYPE as u32));
    assert!(BlockEntityKind::is_valid_id(
        NO_BLOCK_ENTITY_TYPE as u32 - 1
    ));

    let update = |kind: i32| {
        let mut body = 0x0123_4567_89AB_CDEFu64.to_be_bytes().to_vec();
        write_varint(&mut body, kind);
        body.extend_from_slice(&[10, 0]);
        body
    };
    let conduit = BlockEntityKind::Conduit.to_u32() as i32;
    for ids in [ids(), ids775()] {
        assert_eq!(
            block_entity_data(ids, &update(26)).as_deref(),
            Some(&update(conduit)[..])
        );
        assert_eq!(
            block_entity_data(ids, &update(25)).as_deref(),
            Some(&update(NO_BLOCK_ENTITY_TYPE)[..])
        );
    }
}

#[test]
fn a_775_section_keeps_its_length_and_moves_its_states() {
    let mut one = vec![0x01, 0x00, 0x00, 0x02];
    one.extend_from_slice(&container_bytes(0, &[24_687], &[]));
    one.extend_from_slice(&empty_biomes());
    let out = sections(ids775(), &one).expect("a whole section");
    assert_eq!(
        out.len(),
        one.len(),
        "no fluid count added; both ids take three bytes"
    );
    let mut r = Reader::new(&out);
    assert_eq!(
        r.take(4),
        Some(&[0x01, 0x00, 0x00, 0x02][..]),
        "both counts as sent"
    );
    assert_eq!(r.u8(), Some(0));
    assert_eq!(r.varint(), Some(30_517));
}

#[test]
fn chunk_block_entities_move_and_beds_are_left_out() {
    let entry = |kind: i32, tag: &[u8]| {
        let mut out = vec![0x12, 0x00, 0x40];
        write_varint(&mut out, kind);
        out.extend_from_slice(tag);
        out
    };
    let empty_compound = [10u8, 0];
    let no_tag = [0u8];
    let mut wire = Vec::new();
    write_varint(&mut wire, 3);
    wire.extend_from_slice(&entry(26, &empty_compound));
    wire.extend_from_slice(&entry(25, &empty_compound));
    wire.extend_from_slice(&entry(27, &no_tag));
    let light = [0xAA, 0xBB];
    wire.extend_from_slice(&light);

    for ids in [ids(), ids775()] {
        let mut r = Reader::new(&wire);
        let mut out = Vec::new();
        chunk_block_entities(ids, &mut r, &mut out).expect("a whole list");
        assert_eq!(r.rest(), light, "the light is not walked");

        let mut want = Vec::new();
        write_varint(&mut want, 2);
        want.extend_from_slice(&entry(25, &empty_compound));
        want.extend_from_slice(&entry(26, &no_tag));
        assert_eq!(out, want);
    }
}

#[test]
fn an_entity_type_past_the_seam_moves() {
    let out = add_entity(ids775(), &add_entity_bytes(130, 77)).expect("a whole packet");
    assert_eq!(
        &*out,
        &add_entity_bytes(134, 77)[..],
        "the data is not a state here"
    );

    let falling = EntityKind::FallingBlock.to_u32() as i32;
    let out = add_entity(ids775(), &add_entity_bytes(falling, 24_687)).unwrap();
    assert_eq!(&*out, &add_entity_bytes(falling, 30_517)[..]);
}

#[test]
fn a_kill_stat_moves_its_entity_type() {
    let mut body = Vec::new();
    write_varint(&mut body, 1);
    write_varint(&mut body, STAT_KILLED_BY);
    write_varint(&mut body, 130);
    write_varint(&mut body, 2);
    let out = award_stats(ids775(), &body).unwrap();
    let mut r = Reader::new(&out);
    assert_eq!(r.count(), Some(1));
    assert_eq!(
        (r.varint(), r.varint(), r.varint()),
        (Some(STAT_KILLED_BY), Some(134), Some(2))
    );
}

#[test]
fn a_775_container_keeps_its_layout_and_moves_its_ids() {
    let container = DataComponentKind::Container.to_u32() as i32;
    let stack = |item: i32| {
        let mut body = Vec::new();
        for v in [1, 1, 1, 0, container, 2, 1, item, 3, 0, 0, 0] {
            write_varint(&mut body, v);
        }
        body
    };
    let wire = stack(26);
    let out = translated(|r, out| item_stack(ids775(), r, out), &wire);
    assert_eq!(out, stack(53));

    let mut cursor = std::io::Cursor::new(&out[..]);
    azalea_inventory::ItemStack::azalea_read(&mut cursor).expect("decodes as 26.2");
    assert_eq!(cursor.position() as usize, out.len());
}

#[test]
fn a_775_slot_display_keeps_its_type_and_moves_its_ids() {
    let mut wire = Vec::new();
    for v in [SLOT_DISPLAY_ONLY_WITH_COMPONENT, SLOT_DISPLAY_ITEM, 26, 78] {
        write_varint(&mut wire, v);
    }
    let out = translated(|r, out| slot_display(ids775(), r, out), &wire);
    let mut want = Vec::new();
    for v in [SLOT_DISPLAY_ONLY_WITH_COMPONENT, SLOT_DISPLAY_ITEM, 53, 81] {
        write_varint(&mut want, v);
    }
    assert_eq!(out, want);
}

#[test]
fn an_attribute_modifier_component_moves_its_attribute() {
    use azalea_inventory::components::{
        AttributeModifier, AttributeModifierDisplay, AttributeModifiers, AttributeModifiersEntry,
        EquipmentSlotGroup,
    };
    use azalea_registry::builtin::Attribute;

    let wire_value = AttributeModifiers {
        modifiers: vec![AttributeModifiersEntry {
            kind: Attribute::from_u32(0).unwrap(),
            modifier: AttributeModifier {
                id: "minecraft:test".into(),
                amount: 2.0,
                operation:
                    azalea_core::attribute_modifier_operation::AttributeModifierOperation::AddValue,
            },
            slot: EquipmentSlotGroup::Any,
            display: AttributeModifierDisplay::Default,
        }],
    };
    let kind = DataComponentKind::AttributeModifiers.to_u32() as i32;
    let mut body = Vec::new();
    for v in [1, 1, 1, 0, kind] {
        write_varint(&mut body, v);
    }
    wire_value.azalea_write(&mut body).unwrap();

    let out = translated(|r, out| item_stack(ids775(), r, out), &body);
    let mut cursor = std::io::Cursor::new(&out[..]);
    let stack = azalea_inventory::ItemStack::azalea_read(&mut cursor).expect("decodes as 26.2");
    assert_eq!(cursor.position() as usize, out.len());
    let azalea_inventory::ItemStack::Present(data) = stack else {
        panic!("a present stack");
    };
    let got = data
        .component_patch
        .get::<AttributeModifiers>()
        .expect("kept");
    assert_eq!(got.modifiers[0].kind, Attribute::Armor);
    assert_eq!(got.modifiers[0].modifier.amount, 2.0);
}

fn cube_data(entity: i32, size_at: u8) -> Box<[u8]> {
    let mut body = Vec::new();
    write_varint(&mut body, entity);
    body.extend_from_slice(&[0, 0, 0x01]);
    body.push(size_at);
    write_varint(&mut body, 1);
    write_varint(&mut body, 3);
    body.push(0xFF);
    framed(native_id(Direction::Clientbound, "set_entity_data"), &body)
}

#[test]
fn a_slimes_size_moves_past_ageable_mobs_fields() {
    use azalea::connection::PacketTranslator as _;
    let mut t = Translator::for_protocol(775).expect("775 has a hop");
    let add_entity = native_id(Direction::Clientbound, "add_entity");
    let slime = EntityKind::Slime.to_u32() as i32;
    let creeper = EntityKind::Creeper.to_u32() as i32;

    let _ = t.inbound(
        ConnectionProtocol::Game,
        framed(add_entity, &add_entity_bytes(slime, 0)),
    );
    assert_eq!(
        &*t.inbound(ConnectionProtocol::Game, cube_data(11, 16)),
        &*cube_data(11, 18),
        "the size is where 26.2's Slime reads it"
    );
    assert_eq!(
        &*t.inbound(ConnectionProtocol::Game, cube_data(11, 18)),
        &*cube_data(11, 20),
        "anything past 16 moves too"
    );

    let mut creeper_spawn = add_entity_bytes(creeper, 0);
    creeper_spawn[0] = 12;
    let _ = t.inbound(ConnectionProtocol::Game, framed(add_entity, &creeper_spawn));
    assert_eq!(
        &*t.inbound(ConnectionProtocol::Game, cube_data(12, 16)),
        &*cube_data(12, 16)
    );

    let mut removal = Vec::new();
    write_varint(&mut removal, 1);
    write_varint(&mut removal, 11);
    let _ = t.inbound(
        ConnectionProtocol::Game,
        framed(
            native_id(Direction::Clientbound, "remove_entities"),
            &removal,
        ),
    );
    assert_eq!(
        &*t.inbound(ConnectionProtocol::Game, cube_data(11, 16)),
        &*cube_data(11, 16)
    );
}

#[test]
fn a_short_metadata_frame_is_left_alone() {
    let runs = [Run {
        from: 16,
        offset: 2,
    }];
    assert!(shifted_metadata(&[0x0B, 16], &runs).is_none());
    let mut body = vec![0x0B, 16];
    write_varint(&mut body, 1);
    assert!(
        shifted_metadata(&body, &runs).is_none(),
        "an int with no value"
    );
}

fn byte_field(index: u8, value: u8) -> Vec<u8> {
    let mut body = Vec::new();
    write_varint(&mut body, 11);
    body.extend_from_slice(&[index, 0, value]);
    body.push(0xFF);
    body
}

#[test]
fn a_774_sheeps_colour_moves_past_age_locked() {
    use azalea::connection::PacketTranslator as _;
    let wire = PacketTable::v1_21_11();
    let wire_id = |name| wire.id(Phase::Game, Direction::Clientbound, name).unwrap();
    let sheep_native = EntityKind::Sheep.to_u32() as i32;
    let sheep_774 = ids()
        .from_native
        .map(IdSpace::EntityType, sheep_native)
        .expect("774 has sheep");
    let mut t = Translator::for_protocol(774).expect("774 has a hop");

    let _ = t.inbound(
        ConnectionProtocol::Game,
        framed(wire_id("add_entity"), &add_entity_bytes(sheep_774, 0)),
    );
    let set_entity_data = native_id(Direction::Clientbound, "set_entity_data");
    assert_eq!(
        &*t.inbound(
            ConnectionProtocol::Game,
            framed(wire_id("set_entity_data"), &byte_field(17, 14))
        ),
        &*framed(set_entity_data, &byte_field(18, 14)),
        "red wool, where 26.2's Sheep reads it"
    );
    assert_eq!(
        &*t.inbound(
            ConnectionProtocol::Game,
            framed(wire_id("set_entity_data"), &byte_field(0, 1))
        ),
        &*framed(set_entity_data, &byte_field(0, 1)),
        "Entity's own flags do not move"
    );

    let zombie_774 = ids()
        .from_native
        .map(IdSpace::EntityType, EntityKind::Zombie.to_u32() as i32)
        .unwrap();
    let _ = t.inbound(
        ConnectionProtocol::Game,
        framed(wire_id("add_entity"), &add_entity_bytes(zombie_774, 0)),
    );
    assert_eq!(
        &*t.inbound(
            ConnectionProtocol::Game,
            framed(wire_id("set_entity_data"), &byte_field(17, 1))
        ),
        &*framed(set_entity_data, &byte_field(17, 1))
    );
}

#[test]
fn a_failed_metadata_frame_is_not_shifted() {
    use azalea::connection::PacketTranslator as _;
    let wire = PacketTable::v1_21_11();
    let wire_id = |name| wire.id(Phase::Game, Direction::Clientbound, name).unwrap();
    let sheep_774 = ids()
        .from_native
        .map(IdSpace::EntityType, EntityKind::Sheep.to_u32() as i32)
        .unwrap();
    assert_eq!(ids().to_native.map(IdSpace::EntityDataSerializer, 39), None);
    let mut t = Translator::for_protocol(774).unwrap();
    let _ = t.inbound(
        ConnectionProtocol::Game,
        framed(wire_id("add_entity"), &add_entity_bytes(sheep_774, 0)),
    );

    let mut body = Vec::new();
    write_varint(&mut body, 11);
    body.push(17);
    write_varint(&mut body, 39);
    body.extend_from_slice(&[0u8; 12]);
    body.push(0xFF);
    assert!(
        shifted_metadata(
            &body,
            &[Run {
                from: 17,
                offset: 1
            }]
        )
        .is_some(),
        "it would shift"
    );
    assert_eq!(
        &*t.inbound(
            ConnectionProtocol::Game,
            framed(wire_id("set_entity_data"), &body)
        ),
        &*framed(native_id(Direction::Clientbound, "set_entity_data"), &body)
    );
}

#[test]
fn a_tnt_minecarts_priming_event_is_renumbered() {
    use azalea::connection::PacketTranslator as _;
    let event = |entity: i32, id: u8| {
        let mut body = entity.to_be_bytes().to_vec();
        body.push(id);
        body
    };
    let native = native_id(Direction::Clientbound, "entity_event");
    for (h, protocol) in [(hop(), 774), (hop775(), 775)] {
        let wire = PacketTable::for_protocol(protocol).unwrap();
        let wire_id = |name| wire.id(Phase::Game, Direction::Clientbound, name).unwrap();
        let to_wire = |kind: EntityKind| {
            h.ids
                .from_native
                .map(IdSpace::EntityType, kind.to_u32() as i32)
                .unwrap()
        };
        let mut t = Translator::for_protocol(protocol).unwrap();
        let mut cart = add_entity_bytes(to_wire(EntityKind::TntMinecart), 0);
        cart[0] = 12;
        let _ = t.inbound(
            ConnectionProtocol::Game,
            framed(wire_id("add_entity"), &cart),
        );
        let _ = t.inbound(
            ConnectionProtocol::Game,
            framed(
                wire_id("add_entity"),
                &add_entity_bytes(to_wire(EntityKind::Sheep), 0),
            ),
        );

        let sent = |t: &mut Translator, entity, id| {
            t.inbound(
                ConnectionProtocol::Game,
                framed(wire_id("entity_event"), &event(entity, id)),
            )
        };
        assert_eq!(
            &*sent(&mut t, 12, 10),
            &*framed(native, &event(12, 70)),
            "{protocol}: the cart"
        );
        assert_eq!(
            &*sent(&mut t, 11, 10),
            &*framed(native, &event(11, 10)),
            "{protocol}: the sheep"
        );
        assert_eq!(
            &*sent(&mut t, 13, 10),
            &*framed(native, &event(13, 10)),
            "{protocol}: nobody"
        );
        assert_eq!(
            &*sent(&mut t, 12, 3),
            &*framed(native, &event(12, 3)),
            "{protocol}: another event"
        );
    }
}

#[test]
fn a_774_slimes_size_moves_two() {
    use azalea::connection::PacketTranslator as _;
    let wire = PacketTable::v1_21_11();
    let wire_id = |name| wire.id(Phase::Game, Direction::Clientbound, name).unwrap();
    let slime_774 = ids()
        .from_native
        .map(IdSpace::EntityType, EntityKind::Slime.to_u32() as i32)
        .unwrap();
    let mut t = Translator::for_protocol(774).unwrap();
    let _ = t.inbound(
        ConnectionProtocol::Game,
        framed(wire_id("add_entity"), &add_entity_bytes(slime_774, 0)),
    );
    let mut body = Vec::new();
    write_varint(&mut body, 11);
    body.push(16);
    write_varint(&mut body, 1);
    write_varint(&mut body, 3);
    body.push(0xFF);
    assert_eq!(
        &*t.inbound(
            ConnectionProtocol::Game,
            framed(wire_id("set_entity_data"), &body)
        ),
        &*cube_data(11, 18)
    );
}

fn tags_body(registries: &[(&str, &str, Vec<i32>)]) -> Vec<u8> {
    let mut body = Vec::new();
    write_varint(&mut body, registries.len() as i32);
    for (registry, tag, entries) in registries {
        string(&mut body, registry);
        write_varint(&mut body, 1);
        string(&mut body, tag);
        write_varint(&mut body, entries.len() as i32);
        for id in entries {
            write_varint(&mut body, *id);
        }
    }
    body
}

#[test]
fn tags_move_with_their_registries() {
    let wire = tags_body(&[
        ("minecraft:item", "minecraft:logs", vec![1, 26]),
        ("minecraft:worldgen/biome", "minecraft:is_ocean", vec![26]),
        (
            "minecraft:block_entity_type",
            "minecraft:beds",
            vec![25, 26],
        ),
    ]);
    let want = tags_body(&[
        ("minecraft:item", "minecraft:logs", vec![1, 53]),
        ("minecraft:worldgen/biome", "minecraft:is_ocean", vec![26]),
        ("minecraft:block_entity_type", "minecraft:beds", vec![25]),
    ]);
    assert_eq!(update_tags(ids775(), &wire).as_deref(), Some(&want[..]));
    assert!(update_tags(ids775(), &wire[..wire.len() - 1]).is_none());
}

#[test]
fn configuration_tags_are_rewritten_and_moved() {
    let table = |t: &PacketTable| {
        t.id(Phase::Configuration, Direction::Clientbound, "update_tags")
            .expect("update_tags")
    };
    let (wire_id, id) = (table(PacketTable::v26_1_1()), table(PacketTable::native()));
    assert_eq!((wire_id, id), (13, 14));
    let wire = tags_body(&[("minecraft:item", "minecraft:logs", vec![26])]);
    let want = tags_body(&[("minecraft:item", "minecraft:logs", vec![53])]);
    let out = hop775().inbound(ConnectionProtocol::Configuration, framed(wire_id, &wire));
    assert_eq!(&*out, &framed(id, &want)[..]);
    let out = Hop::v776().inbound(ConnectionProtocol::Configuration, framed(10, &[7]));
    assert_eq!(&*out, &framed(11, &[7])[..], "store_cookie");
}

#[test]
fn a_registry_name_finds_its_space() {
    assert_eq!(IdSpace::of_registry("item"), Some(IdSpace::Item));
    assert_eq!(
        IdSpace::of_registry("entity_type"),
        Some(IdSpace::EntityType)
    );
    assert_eq!(IdSpace::of_registry("worldgen/biome"), None);
    assert_eq!(IdSpace::of_registry("block_state"), None, "not a registry");
}

fn ids776() -> &'static Ids {
    &Hop::v776().ids
}

#[test]
fn a_relative_move_packs_on_ground_into_its_properties() {
    let pos_rot = [0x2A, 0, 1, 0, 2, 0, 3, 0x10, 0x20, 1];
    let out = move_entity_pos_rot(ids776(), &pos_rot).unwrap();
    assert_eq!(&*out, &[0x2A, 1, 0, 1, 0, 2, 0, 3, 0x10, 0x20]);
    let out = move_entity_pos(ids776(), &[0x2A, 0, 1, 0, 2, 0, 3, 0]).unwrap();
    assert_eq!(&*out, &[0x2A, 0, 0, 1, 0, 2, 0, 3]);
    let out = move_entity_rot(ids776(), &[0x2A, 0x10, 0x20, 1]).unwrap();
    assert_eq!(&*out, &[0x2A, 1, 0x10, 0x20]);
}

#[test]
fn a_position_sync_drops_its_delta_and_gains_a_path_type() {
    let mut body = vec![0x2A];
    body.extend_from_slice(&[1; 24]);
    body.extend_from_slice(&[2; 24]);
    body.extend_from_slice(&[3; 8]);
    body.push(1);
    let mut want = vec![0x2A, 0];
    want.extend_from_slice(&[1; 24]);
    want.extend_from_slice(&[3; 8]);
    want.push(1);
    assert_eq!(&*entity_position_sync(ids776(), &body).unwrap(), &want[..]);
}

#[test]
fn a_light_mask_becomes_a_trimmed_byte_array() {
    let mut body = vec![5, 6, 2];
    body.extend_from_slice(&0x0102u64.to_be_bytes());
    body.extend_from_slice(&0u64.to_be_bytes());
    body.extend_from_slice(&[0, 0, 0, 1, 0]);
    let out = light_update(ids776(), &body).unwrap();
    assert_eq!(&*out, &[5, 6, 2, 0x02, 0x01, 0, 0, 0, 1, 0]);
}

#[test]
fn a_partial_chat_filter_mask_changes_encoding() {
    let mut body = vec![1];
    body.extend_from_slice(&[0; 16]);
    body.push(2);
    body.push(0);
    string(&mut body, "hi");
    body.extend_from_slice(&[0; 16]);
    body.push(0);
    body.push(0);
    let head = body.len();
    body.push(FILTER_PARTIALLY_FILTERED as u8);
    body.push(1);
    body.extend_from_slice(&0b101u64.to_be_bytes());
    body.extend_from_slice(&[9, 9]);
    let out = player_chat(ids776(), &body).unwrap();
    assert_eq!(&out[..head], &body[..head]);
    assert_eq!(&out[head..], &[2, 1, 0b101, 9, 9]);
}

#[test]
fn the_previous_game_type_becomes_optional() {
    let spawn_info = |previous: u8| {
        let mut b = vec![0];
        string(&mut b, "minecraft:overworld");
        b.extend_from_slice(&[0; 8]);
        b.extend_from_slice(&[1, previous, 0, 0, 0, 0, 63]);
        b
    };
    let mut body = spawn_info(0xFF);
    body.push(3);
    let mut want = spawn_info(0);
    want.push(3);
    assert_eq!(&*respawn(ids776(), &body).unwrap(), &want[..]);
    let mut body = spawn_info(2);
    body.push(3);
    let mut want = spawn_info(3);
    want.push(3);
    assert_eq!(&*respawn(ids776(), &body).unwrap(), &want[..]);
}

#[test]
fn a_swing_becomes_a_swing_animation_and_the_rest_renumber() {
    let swing = Hop::v776().watched.swing_animation;
    let (id, body) = animate(swing, &[0x2A, ANIMATE_SWING_OFF]).unwrap();
    assert_eq!(id, Some(swing));
    assert_eq!(
        &*body,
        &[0x2A, 1, SWING_WHACK as u8, SWING_DEFAULT_TICKS as u8]
    );
    let (id, body) = animate(swing, &[0x2A, ANIMATE_MAGIC_CRIT]).unwrap();
    assert_eq!(id, None);
    assert_eq!(&*body, &[0x2A, 2]);
}

#[test]
fn a_command_argument_type_moves() {
    let mut body = vec![2, 0, 1, 1];
    body.push(0x02 | 0x08 | 0x10);
    body.push(0);
    body.push(0);
    string(&mut body, "who");
    body.push(56);
    string(&mut body, "minecraft:ask_server");
    body.push(0);
    let out = commands(ids776(), &body).unwrap();
    let mut want = body.clone();
    let at = want.iter().position(|&b| b == 56).unwrap();
    want[at] = 61;
    assert_eq!(&*out, &want[..]);
}

#[test]
fn measured_values_share_one_probe() {
    const INT: i32 = 1;
    const STRING: i32 = 4;
    let mut body = vec![9];
    string(&mut body, &"x".repeat(5000));
    write_varint(&mut body, 300);
    let whole = body.len();
    body.extend_from_slice(&[3, b'a', b'b']);

    let (mut r, mut out, mut probe) = (Reader::new(&body), Vec::new(), Vec::new());
    for (serializer, left) in [(-1, 5007), (STRING, 5), (INT, 3)] {
        copy_payload(&mut r, &mut out, &mut probe, serializer, |cursor| {
            azalea::entity::EntityDataValue::azalea_read(cursor).is_ok()
        })
        .expect("a whole value");
        assert_eq!(r.remaining(), left);
        assert_eq!(out, body[..body.len() - left]);
    }
    let cut = copy_payload(&mut r, &mut out, &mut probe, STRING, |cursor| {
        azalea::entity::EntityDataValue::azalea_read(cursor).is_ok()
    });
    assert!(cut.is_none());
    assert_eq!(r.rest(), &body[whole..], "nothing was taken");
    assert_eq!(out, body[..whole], "and nothing was written");
}

#[test]
fn consume_effects_are_measured_in_place() {
    let mut body = vec![3, 0, 0];
    body.extend_from_slice(&1f32.to_be_bytes());
    body.extend_from_slice(&[2, 0, 0]);
    body.extend_from_slice(&1f32.to_be_bytes());
    let whole = body.len();
    body.push(0xAA);

    let (mut r, mut out) = (Reader::new(&body), Vec::new());
    consume_effects(ids776(), Way::In, &mut r, &mut out).expect("a whole list");
    assert_eq!(out, body[..whole]);
    assert_eq!(r.rest(), [0xAA]);

    let mut r = Reader::new(&body[..whole - 1]);
    assert!(consume_effects(ids776(), Way::In, &mut r, &mut Vec::new()).is_none());
}

#[test]
fn pot_sherds_become_templates_and_a_brick_side_is_empty() {
    let brick = ids776()
        .from_native
        .map(
            IdSpace::Item,
            azalea_registry::builtin::ItemKind::Brick.to_u32() as i32,
        )
        .unwrap();
    let mut wire = Vec::new();
    write_varint(&mut wire, 2);
    write_varint(&mut wire, 25);
    write_varint(&mut wire, brick);
    let out = walked(ids776(), Way::In, DataComponentKind::PotDecorations, &wire);
    assert_eq!(out, [1, 25, 1, 0, 0, 0, 0, 0]);
    let back = walked(ids776(), Way::Out, DataComponentKind::PotDecorations, &out);
    let mut want = vec![4, 25];
    for _ in 0..3 {
        write_varint(&mut want, brick);
    }
    assert_eq!(back, want);
}

#[test]
fn an_inline_trim_material_becomes_a_palette_id() {
    let description = [8u8, 0, 1, b'x'];
    let mut wire = vec![0];
    string(&mut wire, "iron");
    wire.push(1);
    string(&mut wire, "minecraft:iron");
    string(&mut wire, "iron_darker");
    wire.extend_from_slice(&description);
    let mut want = vec![0];
    string(&mut want, "minecraft:trim/iron");
    want.extend_from_slice(&description);
    let mut out = Vec::new();
    trim_material(Way::In, &mut Reader::new(&wire), &mut out).unwrap();
    assert_eq!(out, want);
    let mut back = Vec::new();
    trim_material(Way::Out, &mut Reader::new(&want), &mut back).unwrap();
    let mut plain = vec![0];
    string(&mut plain, "iron");
    plain.push(0);
    plain.extend_from_slice(&description);
    assert_eq!(back, plain);
}

#[test]
fn a_trim_material_entry_gets_a_palette_id() {
    use simdnbt::owned::{NbtCompound, NbtTag};
    let mut overrides = NbtCompound::new();
    overrides.insert("minecraft:iron", "iron_darker");
    let mut material = NbtCompound::new();
    material.insert("asset_name", "iron");
    material.insert("override_armor_assets", NbtTag::Compound(overrides));
    let packet = ClientboundRegistryData {
        registry_id: Identifier::new("minecraft:trim_material"),
        entries: vec![
            (
                Identifier::new("minecraft:iron"),
                Some(NbtTag::Compound(material)),
            ),
            (Identifier::new("minecraft:gold"), None),
        ],
    };
    let mut body = Vec::new();
    packet.azalea_write(&mut body).unwrap();
    let out = registry_data(ids776(), &body).expect("rewritten");
    let out = ClientboundRegistryData::azalea_read(&mut std::io::Cursor::new(&*out)).unwrap();
    let Some(NbtTag::Compound(iron)) = &out.entries[0].1 else {
        panic!("iron lost its data");
    };
    assert_eq!(
        iron.string("palette_id")
            .map(|s| s.to_str().into_owned())
            .as_deref(),
        Some("minecraft:trim/iron")
    );
    assert!(!iron.contains("asset_name"));
    assert!(!iron.contains("override_armor_assets"));
    assert!(out.entries[1].1.is_none());
}

#[test]
fn a_random_teleport_gains_directional_particles() {
    let mut wire = vec![1, CONSUME_TELEPORT_RANDOMLY as u8];
    wire.extend_from_slice(&16f32.to_be_bytes());
    let out = walked(ids776(), Way::In, DataComponentKind::DeathProtection, &wire);
    let mut want = wire.clone();
    want.push(1);
    assert_eq!(out, want);
    assert_eq!(
        walked(
            ids776(),
            Way::Out,
            DataComponentKind::DeathProtection,
            &want
        ),
        wire
    );
}

#[test]
fn a_map_color_is_left_out() {
    let mut wire = vec![1];
    write_varint(&mut wire, 25);
    wire.extend_from_slice(&[1, 0, 45, 0, 0, 0, 7]);
    let out = translated(|r, out| item_stack(ids776(), r, out), &wire);
    assert_eq!(out, [1, 25, 0, 0]);
}

#[test]
fn serverbound_layouts_go_back_to_26_2() {
    let mut accept = vec![7];
    accept.extend_from_slice(&[0; 3 * 8 + 2 * 4]);
    assert_eq!(&*accept_teleportation(ids776(), &accept).unwrap(), &[7]);
    assert_eq!(&*punch(ids776(), &[]).unwrap(), &[0]);
    assert_eq!(&*player_action(ids776(), &[1, 9]).unwrap(), &[] as &[u8]);
    assert_eq!(&*player_action(ids776(), &[8, 9]).unwrap(), &[7, 9], "stab");
    assert_eq!(&*player_action(ids776(), &[0, 9]).unwrap(), &[0, 9]);
    let mut sign = vec![0; 8];
    for line in ["a", "b", "c", "d"] {
        string(&mut sign, line);
    }
    sign.push(1);
    let mut want = vec![0; 8];
    want.push(1);
    want.extend_from_slice(&sign[8..sign.len() - 1]);
    assert_eq!(&*sign_update(ids776(), &sign).unwrap(), &want[..]);
}

#[test]
fn a_punch_is_a_main_hand_swing_on_the_wire() {
    let h = Hop::v776();
    let out = h.outbound(
        ConnectionProtocol::Game,
        framed(native_serverbound("punch"), &[]),
    );
    let swing = PacketTable::v26_2()
        .id(Phase::Game, Direction::Serverbound, "swing")
        .unwrap();
    assert_eq!(&*out, &framed(swing, &[0])[..]);
    let change = framed(
        native_serverbound("player_action"),
        &[1, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0],
    );
    assert!(h.outbound(ConnectionProtocol::Game, change).is_empty());
}
