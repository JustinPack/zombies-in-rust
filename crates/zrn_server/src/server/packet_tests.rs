//! Protocol boundary regression tests. These do not claim gameplay parity.
use super::{network_frame::{PacketKind, PacketOutcome}, stock};

#[test]
fn time_sync_uses_two_big_endian_longs_and_exact_length() {
    let body = [0, 0, 0, 0, 0, 0, 0, 42, 255, 255, 255, 255, 255, 255, 255, 255];
    assert_eq!(PacketKind::decode_time_sync(&body), Some((42, -1)));
    assert_eq!(&PacketKind::record_time_sync(42, -1)[..3], &[134, 0, 100]);
    assert_eq!(&PacketKind::record_time_sync(42, -1)[3..], &body);
    for n in 0..body.len() { assert!(PacketKind::decode_time_sync(&body[..n]).is_none()); }
    let mut extra = body.to_vec();
    extra.push(0);
    assert!(PacketKind::decode_time_sync(&extra).is_none());
}

#[test]
fn request_data_rejects_unknown_enums_and_payloads() {
    for kind in [1, 4] {
        for id in 0..=5 { assert_eq!(stock::request(&[134, 0, 43, kind, id]), Some((kind, id))); }
    }
    for frame in [&[134, 0, 43][..], &[134, 0, 43, 1], &[134, 0, 43, 1, 6],
                  &[134, 0, 43, 3, 1], &[134, 0, 43, 1, 1, 0], &[133, 0, 43, 1, 1]] {
        assert!(stock::request(frame).is_none());
    }
}

#[test]
fn movement_publication_matches_the_movement_decoder() {
    let position = stock::Position { x: 100, y: 200, z: 0.5 };
    for asleep in [false, true] {
        let frame = position.motion(12, asleep);
        assert_eq!(&frame[..3], &[134, 0, 13]);
        let movement = crate::network::decode_player_movement(&frame[3..]).unwrap();
        assert_eq!(movement.reported_slot.0, 12);
        assert_eq!(movement.prediction.position(), [100.5, 200.5, 0.5]);
        assert_eq!(movement.flags, if asleep { 4 } else { 0 });
        assert!(!movement.disconnected);
        assert_eq!(movement.hit_vehicle_id, -1);
        for n in 0..frame.len() - 3 {
            assert!(crate::network::decode_player_movement(&frame[3..3 + n]).is_err());
        }
    }
}

#[test]
fn movement_prediction_variants_and_variable_counts_are_bounded() {
    for kind in 0..=12 {
        for count in 0..=2 {
            let mut b = vec![0, 0, kind];
            for value in [100.5_f32, 200.5, 0.0, 1.0, 2.0, 0.5] { b.extend(value.to_be_bytes()); }
            b.push(8);
            if kind == 2 {
                b.extend(101.5_f32.to_be_bytes());
                b.extend(201.5_f32.to_be_bytes());
            }
            b.extend([0, 0, count]);
            for id in 0..count {
                b.push(id);
                b.extend(0.5_f32.to_be_bytes());
            }
            b.extend([0, 255, 255]);
            let decoded = crate::network::decode_player_movement(&b).unwrap();
            assert_eq!(decoded.prediction.kind.tag(), kind);
            assert_eq!(decoded.prediction.path_find_x, if kind == 2 { 101.5 } else { 100.5 });
            assert_eq!(decoded.variables.len(), usize::from(count));
            assert_eq!(decoded.prediction.prediction_time_remaining(), 2.0);
            for n in 0..b.len() { assert!(crate::network::decode_player_movement(&b[..n]).is_err()); }
            b.push(0);
            assert!(matches!(crate::network::decode_player_movement(&b),
                            Err(crate::network::DecodeError::TrailingBytes { count: 1 })));
        }
    }
}

#[test]
fn arbitrary_short_inputs_do_not_panic_in_shared_decoders() {
    let mut seed = 0x42_22_02_u32;
    for len in 0..256 {
        for _ in 0..16 {
            let bytes: Vec<u8> = (0..len).map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed >> 24) as u8
            }).collect();
            let _ = stock::Login::parse(&bytes);
            let _ = stock::request(&bytes);
            let _ = stock::command_route(&bytes);
            let _ = crate::network::decode_player_movement(&bytes);
            let _ = PacketKind::decode_time_sync(&bytes);
            let _ = PacketKind::decode_play_world_sound(&bytes, 256);
            let _ = PacketKind::decode_add_ticket(&bytes, 32, 2048);
            let _ = PacketKind::decode_viewed_ticket(&bytes, 32);
            let _ = PacketKind::decode_remove_ticket(&bytes);
        }
    }
}

#[test]
fn multipart_lobby_waits_for_delivery_and_matching_ack() {
    let mut transfer = stock::LobbyTransfer::default();
    let mut queue = std::collections::VecDeque::new();
    let image = vec![7; 201 * 1024];
    transfer.enqueue_file(&mut queue, 1, &image);
    assert_eq!(queue.len(), 200);
    assert!(transfer.acknowledge(1, &mut queue, 0));
    assert_eq!(queue.len(), 200); // an early ack cannot advance undelivered data
    while let Some(frame) = queue.pop_front() { transfer.accepted(&frame, 100); }
    assert!(transfer.pending());
    assert!(transfer.acknowledge(2, &mut queue, 200));
    assert!(queue.is_empty());
    assert!(transfer.acknowledge(1, &mut queue, 200));
    assert_eq!(queue.len(), 1);
    let frame = queue.pop_front().unwrap();
    assert_eq!(&frame[..5], &[134, 0, 43, 3, 1]);
    assert_eq!(u32::from_be_bytes(frame[9..13].try_into().unwrap()), 200 * 1024);
    transfer.accepted(&frame, 200);
    assert!(!transfer.pending());
    assert!(transfer.acknowledge(1, &mut queue, 201));
    assert!(queue.is_empty());
}

#[test]
fn packet_outcomes_only_treat_malformed_data_as_terminal() {
    assert!(!PacketOutcome::Accepted.terminal());
    assert!(!PacketOutcome::Denied.terminal());
    assert!(!PacketOutcome::Stale.terminal());
    assert!(!PacketOutcome::Unsupported.terminal());
    assert!(PacketOutcome::Malformed.terminal());
    assert_eq!(PacketOutcome::from_valid(true), PacketOutcome::Accepted);
    assert_eq!(PacketOutcome::from_valid(false), PacketOutcome::Denied);
    assert_eq!(PacketOutcome::from_strict(false), PacketOutcome::Malformed);
}

#[test]
fn container_outcomes_preserve_compartment_and_staleness() {
    let pos = stock::Position { x: 100, y: 200, z: 0.0 };
    let corpse = [0, 0, 1, 0, 0, 0, 100, 0, 0, 0, 200, 0, 0, 2];
    let object = [0, 0, 3, 0, 0, 0, 100, 0, 0, 0, 200, 0, 0, 2];
    assert_eq!(super::inventory::container_outcome(&corpse, pos), PacketOutcome::Accepted);
    assert_eq!(super::inventory::container_outcome(&object, pos), PacketOutcome::Stale);
    let moved = stock::Position { x: 102, ..pos };
    assert_eq!(super::inventory::container_outcome(&corpse, moved), PacketOutcome::Stale);
    let mut bad = corpse.to_vec();
    bad[2] = 255;
    assert_eq!(super::inventory::container_outcome(&bad, pos), PacketOutcome::Malformed);
    let mut trailing = corpse.to_vec();
    trailing.push(0);
    assert_eq!(super::inventory::container_outcome(&trailing, pos), PacketOutcome::Malformed);
}
