//! `LeashKnotRenderer` draws a leash knot whether or not a lead hangs on it.
use super::*;
use crate::game::native_entity_refs::tests::with_client_game;

/// A knot is a box: six quads.
const KNOT: usize = 6 * 4;

fn drawn(game: &Game<'_>, camera: [f64; 3]) -> usize {
    let mut out = Vec::new();
    game.leash_geometry(camera.into(), 1.0, &mut out);
    out.len()
}

#[test]
#[ignore = "daily"]
fn a_summoned_knot_draws_without_a_lead_within_32_blocks() {
    with_client_game(|game| {
        game.build_registries();
        game.set_allow_commands(true);
        let chunk = horizon_client::chunk::Chunk::empty(0, 0);
        game.world.chunks.insert((0, 0), std::sync::Arc::new(chunk));
        game.load_ticking_neighbourhood(0, 0);
        assert!(game.run_command("summon leash_knot 6 200 6"));
        // The knot is at 6.5, 200.375, 6.5.
        assert_eq!(drawn(game, [6.5, 200.375, 38.4]), KNOT);
        assert_eq!(drawn(game, [6.5, 200.375, 38.5]), 0);
        // A mod's render hooks get its own id.
        let id = game.others.iter().next().unwrap().id;
        assert_eq!(game.knot_id([6, 200, 6]), id);
        assert!(game.run_command("kill @e[type=leash_knot]"));
        assert_eq!(drawn(game, [6.5, 200.375, 8.0]), 0);
    });
}

#[test]
#[ignore = "daily"]
fn a_servers_knot_draws_once_with_or_without_its_mob() {
    with_client_game(|game| {
        game.mobs.clear();
        let camera = [0.5, 64.0, 4.0];
        assert!(game.spawn_remote_object(
            7,
            "minecraft:leash_knot",
            [0.0, 64.0, 0.0],
            (0.0, 0.0, 0.0),
            0
        ));
        assert_eq!(drawn(game, camera), KNOT);
        // Its mob comes into range: one rope more, and still one knot.
        let kind = game.res.mob_types()["minecraft:pig"].clone();
        let at = horizon_core::geometry::Vec3::new(3.0, 64.0, 0.5);
        let mut pig = horizon_client::mobs::Mob::new(90, kind, at, 0.0);
        pig.extra.leash = Some(Holder::Knot([0, 64, 0]));
        game.mobs.push(pig);
        // A rope is two strips of 24 segments, each drawn from both sides.
        assert_eq!(drawn(game, camera), KNOT + 2 * 24 * 2 * 4);
    });
}
