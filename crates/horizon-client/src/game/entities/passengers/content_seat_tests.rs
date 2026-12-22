use super::*;

#[test]
#[ignore = "daily"]
fn content_seats_keep_independent_offsets() {
    super::super::native_entity_refs::tests::with_game(|game| {
        use std::sync::Arc;
        let mut kind = game.res.mob_types().get("minecraft:cow").unwrap().clone();
        Arc::make_mut(&mut kind).passenger_attachments = vec![[1.0, 2.0, 3.0], [-1.0, 4.0, 5.0]];
        let vehicle = horizon_client::mobs::Mob::new(1, kind, Vec3::ZERO, 0.0);
        assert_eq!(
            riders::passenger_attachment_at(&vehicle, 0),
            [1.0, 2.0, 3.0]
        );
        assert_eq!(
            riders::passenger_attachment_at(&vehicle, 1),
            [-1.0, 4.0, 5.0]
        );
    });
}
