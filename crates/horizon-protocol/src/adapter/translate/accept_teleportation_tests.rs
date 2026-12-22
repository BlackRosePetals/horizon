use super::*;

#[test]
fn synthesizes_move_player_pos_rot_for_pre_26_3_versions() {
    let mut input = Writer::new();
    input.varint(42);
    input.f64(12.5);
    input.f64(64.0);
    input.f64(-3.25);
    input.f32(90.0);
    input.f32(-15.5);

    let mut expected_accept = Writer::new();
    expected_accept.varint(42);
    let mut expected_pos_rot = Writer::new();
    expected_pos_rot.f64(12.5);
    expected_pos_rot.f64(64.0);
    expected_pos_rot.f64(-3.25);
    expected_pos_rot.f32(90.0);
    expected_pos_rot.f32(-15.5);
    expected_pos_rot.u8(0);

    for version in [
        ServerVersion::V1_21_1,
        ServerVersion::V1_21_3,
        ServerVersion::V1_21_4,
        ServerVersion::V1_21_11,
        ServerVersion::V26_2,
    ] {
        let session = Session::new(version);
        let accept_id = version
            .serverbound_id(
                State::Play,
                packet_ids::play::serverbound::ACCEPT_TELEPORTATION,
            )
            .unwrap();
        let pos_rot_id = version
            .serverbound_id(
                State::Play,
                packet_ids::play::serverbound::MOVE_PLAYER_POS_ROT,
            )
            .unwrap();

        let (primary_id, primary_payload) = serverbound(
            &session,
            State::Play,
            packet_ids::play::serverbound::ACCEPT_TELEPORTATION,
            &input.data,
        )
        .unwrap()
        .unwrap();

        let outgoing = session.take_outgoing();
        assert_eq!(outgoing.len(), 1, "version {version:?}");
        let mut r = Reader::new(&outgoing[0]);
        let follow_id = r.varint().unwrap();
        let follow_payload = r.rest().to_vec();

        if version == ServerVersion::V1_21_3 {
            assert_eq!(primary_id, pos_rot_id);
            assert_eq!(primary_payload, expected_pos_rot.data);
            assert_eq!(follow_id, accept_id);
            assert_eq!(follow_payload, expected_accept.data);
        } else {
            assert_eq!(primary_id, accept_id, "version {version:?}");
            assert_eq!(primary_payload, expected_accept.data, "version {version:?}");
            assert_eq!(follow_id, pos_rot_id, "version {version:?}");
            assert_eq!(follow_payload, expected_pos_rot.data, "version {version:?}");
        }
    }
}
