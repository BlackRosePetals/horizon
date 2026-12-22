use super::Game;
use horizon_client::items::ItemStack;

/// A windowless game from the prepared resources with a resident chunk and
/// a jukebox at (0, 64, 0), recording its game events; `None` without the
/// resources. `f` gets the game and the disc.
fn with_jukebox(f: impl FnOnce(&mut Game<'_>, &ItemStack)) -> Option<Vec<String>> {
    use crate::game::{Audio, Options, Progress, Settings, load_resources};
    let root = std::path::PathBuf::from(std::env::var_os("HORIZON_TEST_RESOURCES")?);
    let settings = Settings::default();
    let loaded = load_resources(
        horizon_assets::resource_source::ResourceRoot::directory(root.clone()),
        Vec::new(),
        None,
        &root,
        &settings,
        std::time::Instant::now(),
        false,
        crate::game::execution_role::ExecutionRole::IntegratedServer,
        &Progress::new(),
        &mut |_, _| unreachable!(),
    )
    .ok()?;
    let mut options = Options::parse(std::iter::empty()).unwrap().unwrap();
    options.resources = root.clone();
    options.execution_role = crate::game::execution_role::ExecutionRole::IntegratedServer;
    let mut game = Game::new(
        &loaded.resources,
        loaded.pack,
        loaded.gui.unwrap(),
        options,
        settings,
        Audio::silent(&horizon_assets::resource_source::ResourceSource::directory(
            root.to_path_buf(),
        )),
        None,
    )
    .unwrap();
    game.world.chunks.insert(
        (0, 0),
        std::sync::Arc::new(horizon_client::chunk::Chunk::empty(0, 0)),
    );
    let jukebox = game
        .pack
        .assets
        .registry
        .default_state("minecraft:jukebox")?;
    game.world.set(0, 64, 0, jukebox).unwrap();
    let disc = ItemStack::new("minecraft:music_disc_cat", 1);
    crate::game::dispense_fixture::start_recording();
    f(&mut game, &disc);
    Some(crate::game::dispense_fixture::stop_recording())
}

fn stops(lines: &[String]) -> Vec<&String> {
    lines
        .iter()
        .filter(|l| l.ends_with("minecraft:jukebox_stop_play"))
        .collect()
}

/// `JukeboxSongPlayer.stop` posts `JUKEBOX_STOP_PLAY` at the jukebox, and
/// `popOutTheItem` (the disc taken out by hand) and the end of a song both
/// reach it. Horizon stopped the sound and told the parrots but posted the
/// vibration only when the block itself was broken, so pulling the disc out
/// was silent to a sculk sensor beside it.
#[test]
#[ignore = "daily"]
fn a_jukebox_that_stops_tells_the_listeners() {
    let Some(lines) = with_jukebox(|game, disc| {
        assert!(
            game.use_jukebox(
                [0, 64, 0],
                game.world.block(0, 64, 0),
                Some(disc),
                horizon_world::level::UseBranch::ItemOn,
            ) == Some(mod_api::InteractionResult::Success),
            "the disc goes in"
        );
        assert!(
            game.use_jukebox(
                [0, 64, 0],
                game.world.block(0, 64, 0),
                None,
                horizon_world::level::UseBranch::WithoutItem,
            ) == Some(mod_api::InteractionResult::Success),
            "the empty hand pops it out"
        );
    }) else {
        return;
    };
    assert_eq!(
        stops(&lines),
        vec![&"G 0,64,0 minecraft:jukebox_stop_play".to_owned()],
        "{lines:?}"
    );

    // The end of a song is the same stop: tick until the song is over.
    let Some(lines) = with_jukebox(|game, disc| {
        assert!(
            game.use_jukebox(
                [0, 64, 0],
                game.world.block(0, 64, 0),
                Some(disc),
                horizon_world::level::UseBranch::ItemOn,
            ) == Some(mod_api::InteractionResult::Success),
            "the disc goes in"
        );
        for _ in 0..40_000 {
            let playing = matches!(
                game.world.block_entities.get(&(0, 64, 0)),
                Some(horizon_client::containers::BlockEntity::Jukebox(j)) if j.playing
            );
            if !playing {
                break;
            }
            game.tick_jukebox((0, 64, 0));
        }
        // JukeboxSongPlayer.stop posts only while a song plays: taking
        // the finished disc out is silent.
        assert!(
            game.use_jukebox(
                [0, 64, 0],
                game.world.block(0, 64, 0),
                None,
                horizon_world::level::UseBranch::WithoutItem,
            ) == Some(mod_api::InteractionResult::Success),
            "the empty hand pops it out"
        );
    }) else {
        return;
    };
    assert_eq!(
        stops(&lines).len(),
        1,
        "the song's own end posts it once, its removal after it nothing: {lines:?}"
    );

    // A broken jukebox posts it from the world's spill instead, and a
    // jukebox that never held a disc posts nothing at all.
    let Some(lines) = with_jukebox(|game, disc| {
        assert!(
            game.use_jukebox(
                [0, 64, 0],
                game.world.block(0, 64, 0),
                Some(disc),
                horizon_world::level::UseBranch::ItemOn,
            ) == Some(mod_api::InteractionResult::Success),
            "the disc goes in"
        );
        game.jukebox_removed([0, 64, 0]);
    }) else {
        return;
    };
    assert!(stops(&lines).is_empty(), "not twice: {lines:?}");
    let Some(lines) = with_jukebox(|game, _| {
        for _ in 0..41 {
            game.tick_jukebox((0, 64, 0));
        }
    }) else {
        return;
    };
    assert!(lines.is_empty(), "{lines:?}");
}
