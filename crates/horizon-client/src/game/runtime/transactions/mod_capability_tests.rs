use super::super::native_entity_refs::tests::with_game;
use horizon_client::chunk::Chunk;
use horizon_client::containers::{BlockEntity, ModBlockEntity, ModBlockEntityFields};
use horizon_core::nbt::{Compound, Tag};
use mod_api::ServerHost;
use mod_api::{BlockSide, HostTransaction, ResourceHandler, move_resources};
use mod_platform::__private::part_tests::{CHEMICALS, ChemTank, Chemical};
use std::sync::Arc;

/// Two mods sharing a capability one of them defines, as Mekanism's chemicals are shared
/// through its API: the first's tank and the second's vat each answer `CHEMICALS`, and a
/// move between them in a committed transaction moves the chemical, kept in their saved
/// data; in an aborted one, both are put back.
#[test]
#[ignore = "daily"]
fn a_chemical_moves_between_two_mods_parts_and_an_abort_puts_it_back() {
    use super::super::native_entity_refs::tests::{declared_part_root, with_game_at};
    let Some(root) = declared_part_root(
        "game::transactions::mod_capability_tests::a_chemical_moves_between_two_mods_parts_and_an_abort_puts_it_back",
    ) else {
        return;
    };
    with_game_at(root, |game| {
        game.options.dedicated = Some(Vec::new());
        game.world
            .chunks
            .insert((0, 0), Arc::new(Chunk::empty(0, 0)));
        let level = game.level("minecraft:overworld").unwrap();
        let hydrogen = Chemical("test:hydrogen".into());
        let mut nbt = Compound::new();
        nbt.insert("chemical".into(), Tag::String("test:hydrogen".into()));
        nbt.insert("amount".into(), Tag::Int(600));
        for (x, id, nbt) in [
            (0, "test:chem_tank", nbt),
            (1, "test:chem_vat", Compound::new()),
        ] {
            let state = game.pack.assets.registry.default_state(id).unwrap();
            game.world.set(x, 64, 0, state).unwrap();
            let fields = ModBlockEntityFields {
                nbt,
                ..Default::default()
            };
            let entity = BlockEntity::Mod(Box::new(ModBlockEntity::new(id.into(), fields)));
            game.world.block_entities.insert((x, 64, 0), entity);
        }
        let host: &mut dyn ServerHost = game;
        let tank = level
            .capability(host, &CHEMICALS, [0, 64, 0], None)
            .unwrap();
        let vat = level
            .capability(host, &CHEMICALS, [1, 64, 0], None)
            .unwrap();
        // Each answered by its own mod.
        assert_ne!(tank.owner(), vat.owner());
        assert!(![tank.owner(), vat.owner()].contains(&"the game".to_owned()));
        let amounts = |host: &mut dyn ServerHost| {
            let side = |x| BlockSide {
                level,
                pos: [x, 64, 0],
                side: None,
            };
            (
                ChemTank(side(0)).amount(host, 0),
                ChemTank(side(1)).amount(host, 0),
            )
        };

        let moved = host.transaction(|host, tx| {
            move_resources(host, &tank, &vat, |c| *c == hydrogen, 250, tx).map_err(drop)
        });
        assert_eq!(moved, Ok(250));
        assert_eq!(amounts(host), (350, 250));
        assert_eq!(vat.resource(host, 0), Some(hydrogen.clone()));

        let aborted = host.transaction(|host, tx| {
            let moved = move_resources(host, &tank, &vat, |_| true, 100, tx);
            assert_eq!(moved.ok(), Some(100));
            assert_eq!(amounts(host), (250, 350));
            Err::<(), ()>(())
        });
        assert!(aborted.is_err());
        assert_eq!(amounts(host), (350, 250));
        assert!(game.transactions.is_empty());
    });
}

/// A mod's attachments on an entity and on a player are kept by a transaction as a block
/// entity's are: a commit keeps what it wrote, an abort puts each map back as it was before
/// the transaction first reached it (none for an entity that had none), and a guest's is
/// put back wherever their state lives at the abort, swapped in for their turn or not.
#[test]
#[ignore = "daily"]
fn entity_and_player_attachments_stay_on_commit_and_go_back_on_abort() {
    use horizon_client::entities::ArmorStand;
    use horizon_core::geometry::Vec3;
    use mod_api::{AttachmentType, Holder};
    const ENERGY: AttachmentType<i32> = AttachmentType {
        namespace: "robot",
        name: "energy",
        default: || 0,
        codec: None,
        copy_on_death: false,
        sync: false,
    };
    with_game(|game| {
        game.options.dedicated = Some(Vec::new());
        game.world
            .chunks
            .insert((0, 0), Arc::new(Chunk::empty(0, 0)));
        game.armor_stands.push(ArmorStand::new(13, Vec3::ZERO, 0.0));
        game.armor_stands.push(ArmorStand::new(14, Vec3::ZERO, 0.0));
        let guest = 0x5eed_u128;
        let config = horizon_client::lan::hub::HubConfig {
            default_game_mode: 0,
            guest_commands: false,
            force_game_mode: false,
            hardcore: false,
            view_distance: 10,
            simulation_distance: 10,
            dimension: "minecraft:overworld".into(),
            allow_flight: false,
            seed: 0,
            max_players: 20,
            integrated: false,
            levels: Default::default(),
            level_seeds: Default::default(),
        };
        game.lan_host(
            super::super::lan::LanSettings {
                port: 0,
                guest_commands: false,
                force_game_mode: false,
            },
            horizon_client::lan::NetConfig {
                announce: false,
                ..horizon_client::lan::NetConfig::lan(0, "test".into(), 2)
            },
            config,
        )
        .unwrap();
        let level = game.level(game.dim.id()).unwrap();
        let player_ref = game.fake_player(level, guest, "test").unwrap();
        let conn = game
            .lan
            .as_ref()
            .unwrap()
            .hub
            .guests
            .iter()
            .find(|g| g.entity_id as u32 == player_ref.entity().id())
            .unwrap()
            .conn;
        let (stand, fresh, player) = (
            Holder::Entity(13),
            Holder::Entity(14),
            Holder::Player(guest),
        );
        let energy = |host: &mut dyn ServerHost, holder| ENERGY.get_existing(host, holder).unwrap();

        let host: &mut dyn ServerHost = game;
        let done = host.transaction(|host, _| {
            ENERGY.set(host, stand, 100)?;
            ENERGY.set(host, player, 40)
        });
        assert_eq!(done, Ok(()));
        assert_eq!(
            (energy(host, stand), energy(host, player)),
            (Some(100), Some(40))
        );

        // Aborted, with a committed child inside: both maps as they were, and the entity
        // that had no value has none.
        let aborted: Result<(), _> = host.transaction(|host, _| {
            ENERGY.set(host, stand, 250)?;
            ENERGY.set(host, player, 90)?;
            ENERGY.set(host, fresh, 7)?;
            host.transaction(|host, _| ENERGY.set(host, stand, 300))?;
            assert_eq!(energy(host, stand), Some(300));
            Err(mod_api::AttachmentError::MissingHolder)
        });
        assert!(aborted.is_err());
        assert_eq!(
            (energy(host, stand), energy(host, player)),
            (Some(100), Some(40))
        );
        assert_eq!(energy(host, fresh), None);

        // Written while the guest's state is swapped in for their turn, aborted after it
        // is swapped back out: the guest's own map is put back.
        game.open_storage_transaction();
        game.lan_acting_uuid = Some(guest);
        std::mem::swap(
            &mut game.player_state.attachments,
            game.lan
                .as_mut()
                .unwrap()
                .hub
                .guests
                .attachments_mut(conn)
                .unwrap(),
        );
        let host: &mut dyn ServerHost = game;
        ENERGY.set(host, player, 70).unwrap();
        std::mem::swap(
            &mut game.player_state.attachments,
            game.lan
                .as_mut()
                .unwrap()
                .hub
                .guests
                .attachments_mut(conn)
                .unwrap(),
        );
        game.lan_acting_uuid = None;
        game.close_storage_transaction(false);
        let host: &mut dyn ServerHost = game;
        assert_eq!(energy(host, player), Some(40));
        assert!(game.transactions.is_empty());
    });
}
