use crate::game::native_player_death::tests::new_guest;
use horizon_client::{
    containers::BlockEntity,
    items::ItemStack,
    lan::{
        playerdata,
        provenance::{ProvenanceHost, maybe_disk_codec},
    },
    save,
};
use horizon_core::provenance::{
    Actor, AlertKind, Cause, Flush, Held, Loaded, Location, Pass, Place, Sink, Transaction,
};
use std::{path::Path, sync::Arc};

const PLAYER: u128 = 123;
const CHUNK: Place = Place::Chunk {
    dim: 0,
    cx: 0,
    cz: 0,
};
const PLAYER_FILE: Place = Place::Player(PLAYER);
const CHEST: Location = Location::Block {
    dim: 0,
    pos: [0, 64, 0],
    slot: 0,
};
const PLAYER_SLOT: Location = Location::PlayerSlot {
    player: PLAYER,
    slot: 0,
};
const ACTOR: Actor = Actor::Player {
    uuid: PLAYER,
    creative: false,
    op: 0,
};

fn ledger(root: &Path) -> (Arc<dyn Sink>, ProvenanceHost) {
    let Loaded::Active(sink) = horizon_antidupe::load_from_server_toml(
        "[antidupe]\nenabled = true\ntrack = 'all'\nlog = ''",
        root,
    ) else {
        panic!("ledger failed to open")
    };
    (sink.clone(), ProvenanceHost::new(sink))
}

fn maximum(stack: &ItemStack) -> u32 {
    match stack.item.as_ref() {
        "minecraft:diamond" => 64,
        _ => 1,
    }
}

fn held(host: &mut ProvenanceHost, at: Location, stack: &mut ItemStack) -> Vec<Held> {
    let mut view = host.hygiene_and_collect(&maximum);
    view.stack(at, stack);
    view.finish()
}

fn move_item(host: &ProvenanceHost, before: &[Held], after: &[Held]) {
    host.transaction(
        &Transaction::new(2, ACTOR, Cause::Click { menu: 1, mode: 1 })
            .closed(true)
            .before(before)
            .after(after),
    );
}

#[test]
fn provenance_a_stale_player_file_conflicts_with_the_saved_destination() {
    let dir = tempfile::tempdir().unwrap();
    let (sink, mut host) = ledger(dir.path());
    let mut guest = new_guest(1, PLAYER);
    let mut sword = ItemStack::new("minecraft:netherite_sword", 1);
    let before = held(&mut host, PLAYER_SLOT, &mut sword);
    host.census(1, Pass::Load, PLAYER_FILE, &before);
    guest.inventory[0] = Some(sword.clone());
    assert!(playerdata::save_disk(&guest, dir.path(), true));
    let file = playerdata::path(dir.path(), PLAYER);
    let stale = std::fs::read(&file).unwrap();
    let after = held(&mut host, CHEST, &mut sword);
    move_item(&host, &before, &after);
    host.census(3, Pass::Save, CHUNK, &after);
    guest.inventory[0] = None;
    assert!(playerdata::save_disk(&guest, dir.path(), true));
    host.census(3, Pass::Save, PLAYER_FILE, &[]);
    host.census(3, Pass::Unload, PLAYER_FILE, &[]);
    sink.flush(Flush::Save);

    std::fs::write(file, stale).unwrap();
    assert!(playerdata::load_disk(
        &mut guest,
        dir.path(),
        &Default::default(),
        true
    ));
    let restored = guest.inventory[0].as_mut().unwrap();
    assert!(restored.stack_id.same_id(sword.stack_id));
    let stale = held(&mut host, PLAYER_SLOT, restored);
    host.census(4, Pass::Load, PLAYER_FILE, &stale);
    let mut alerts = Vec::new();
    sink.alerts(&mut alerts);
    assert!(
        alerts
            .iter()
            .any(|alert| matches!(alert.kind, AlertKind::Resurrection)),
        "{alerts:?}"
    );
}

fn write_chest_region(path: &Path, chests: &[(i32, ItemStack)]) {
    use horizon_core::{
        nbt::{Limits, NamedTag, Tag},
        position::ChunkPos,
    };
    use horizon_world::{
        compression::Compression,
        region::{ChunkRecord, RegionFile},
    };
    let chests = maybe_disk_codec(true, || {
        chests
            .iter()
            .map(|(x, stack)| {
                save::block_entity_encode::encode(
                    (*x, 64, 0),
                    &BlockEntity::Chest(vec![Some(stack.clone())]),
                    "minecraft:chest",
                )
            })
            .collect()
    });
    let record = ChunkRecord::from_nbt(
        &NamedTag {
            name: "".into(),
            tag: Tag::compound([("block_entities", Tag::List(chests))]),
        },
        Compression::Zlib,
        0,
        Limits::saved(),
    )
    .unwrap();
    let mut region = RegionFile::open_writable(path, true).unwrap();
    region.write(ChunkPos::new(0, 0), &record).unwrap();
    region.sync().unwrap();
}

fn read_chest_region(host: &mut ProvenanceHost, path: &Path) -> Vec<Held> {
    use horizon_core::{nbt::Limits, position::ChunkPos};
    let mut region = horizon_world::region::RegionFile::open(path).unwrap();
    let root = region
        .read(ChunkPos::new(0, 0))
        .unwrap()
        .unwrap()
        .nbt(Limits::saved())
        .unwrap();
    let mut view = host.census_view(&maximum);
    let Some(horizon_core::nbt::Tag::List(chests)) = root.tag.get("block_entities") else {
        panic!("region fixture is missing its block entities");
    };
    for tag in chests {
        let ((x, y, z), mut chest) =
            maybe_disk_codec(true, || save::decode_block_entity(tag)).unwrap();
        view.slot(
            Location::Block {
                dim: 0,
                slot: 0,
                pos: [x, y, z],
            },
            &mut chest.slots_mut()[0],
        );
    }
    view.finish()
}

#[test]
fn provenance_two_persisted_chests_with_one_id_confirm_a_collision() {
    let dir = tempfile::tempdir().unwrap();
    let (sink, mut host) = ledger(dir.path());
    let mut sword = ItemStack::new("minecraft:netherite_sword", 1);
    let before = held(&mut host, CHEST, &mut sword);
    host.census(1, Pass::Save, CHUNK, &before);
    sink.flush(Flush::Shutdown);
    drop(host);
    drop(sink);

    let path = dir.path().join("r.0.0.mca");
    write_chest_region(&path, &[(0, sword.clone()), (1, sword.clone())]);
    let Loaded::Active(sink) = horizon_antidupe::load_from_server_toml(
        "[antidupe]\nenabled=true\nmode='quarantine'\nlog=''",
        dir.path(),
    ) else {
        panic!("expected quarantine ledger")
    };
    let mut host = ProvenanceHost::new(sink.clone());
    let both = read_chest_region(&mut host, &path);
    host.census(2, Pass::Load, CHUNK, &both);
    let mut alerts = Vec::new();
    sink.alerts(&mut alerts);
    assert!(
        alerts
            .iter()
            .any(|alert| matches!(alert.kind, AlertKind::LocationCollision)
                && alert.id.same_id(sword.stack_id)
                && !alert.post_crash),
        "{alerts:?}"
    );
    let mut standing = Vec::new();
    sink.standing(&mut standing);
    assert_eq!(standing.len(), 1);
    assert!(standing[0].0.same_id(sword.stack_id) && standing[0].1);
}

#[test]
fn provenance_a_stale_chunk_item_resurrects_after_a_durable_save_without_it() {
    let dir = tempfile::tempdir().unwrap();
    let (sink, mut host) = ledger(dir.path());
    let mut sword = ItemStack::new("minecraft:netherite_sword", 1);
    let before = held(&mut host, CHEST, &mut sword);
    host.census(1, Pass::Load, CHUNK, &before);
    let path = dir.path().join("r.0.0.mca");
    write_chest_region(&path, &[(0, sword.clone())]);
    let old_region = std::fs::read(&path).unwrap();
    let after = held(&mut host, PLAYER_SLOT, &mut sword);
    move_item(&host, &before, &after);
    host.census(3, Pass::Save, CHUNK, &[]);
    host.census(3, Pass::Unload, CHUNK, &[]);
    sink.flush(Flush::Save);

    write_chest_region(&path, &[]);
    std::fs::write(&path, old_region).unwrap();
    let stale = read_chest_region(&mut host, &path);
    host.census(4, Pass::Load, CHUNK, &stale);
    let mut alerts = Vec::new();
    sink.alerts(&mut alerts);
    assert!(
        alerts
            .iter()
            .any(|alert| matches!(alert.kind, AlertKind::Resurrection)),
        "{alerts:?}"
    );
}

#[test]
fn provenance_count_checks_cover_caps_and_closed_survival_totals() {
    let dir = tempfile::tempdir().unwrap();
    let (sink, mut host) = ledger(dir.path());
    let inflated = held(
        &mut host,
        CHEST,
        &mut ItemStack::new("minecraft:totem_of_undying", 2),
    );
    host.census(1, Pass::Load, CHUNK, &inflated);
    let mut diamonds = ItemStack::new("minecraft:diamond", 10);
    let before = held(&mut host, PLAYER_SLOT, &mut diamonds);
    host.census(1, Pass::Load, PLAYER_FILE, &before);
    diamonds.count = 12;
    let after = held(&mut host, PLAYER_SLOT, &mut diamonds);
    move_item(&host, &before, &after);

    let mut alerts = Vec::new();
    sink.alerts(&mut alerts);
    let items: Vec<_> = alerts
        .iter()
        .filter_map(|a| matches!(a.kind, AlertKind::CountInflation).then_some(a.item.as_ref()))
        .collect();
    assert_eq!(items, ["minecraft:totem_of_undying", "minecraft:diamond"]);
}

#[test]
fn provenance_adopts_legacy_slots_idempotently_in_a_previously_saved_holder() {
    let dir = tempfile::tempdir().unwrap();
    let (sink, mut host) = ledger(dir.path());
    host.census(1, Pass::Save, CHUNK, &[]);
    let mut item = ItemStack::new("minecraft:netherite_sword", 1);
    let adopted = held(&mut host, CHEST, &mut item);
    host.census(2, Pass::Load, CHUNK, &adopted);
    assert!(item.stack_id.is_tracked());
    let stable = held(&mut host, CHEST, &mut item);
    host.census(3, Pass::Load, CHUNK, &stable);
    host.census(4, Pass::Save, CHUNK, &stable);
    host.census(5, Pass::Save, CHUNK, &stable);
    let mut alerts = Vec::new();
    sink.alerts(&mut alerts);
    assert!(alerts.is_empty(), "{alerts:?}");
}
fn held_for_chunk(host: &mut ProvenanceHost) -> Vec<Held> {
    held(
        host,
        Location::Entity { uuid: 45, slot: 0 },
        &mut ItemStack::new("minecraft:diamond_sword", 1),
    )
}

#[test]
fn provenance_logout_vehicle_cargo_round_trips_in_the_player_census() {
    use horizon_core::{geometry::Vec3, nbt::Tag, provenance::StackId};
    let dir = tempfile::tempdir().unwrap();
    let (sink, mut host) = ledger(dir.path());
    let mut guest = new_guest(1, PLAYER);
    let mut sword = ItemStack::new("minecraft:diamond_sword", 1);
    sword.stack_id = StackId::from_raw(sink.reserve(1).start);
    let boat_uuid = [1, 2, 3, 4];
    let boat = maybe_disk_codec(true, || {
        horizon_client::entity_nbt::boat_to_nbt(
            "minecraft:oak_chest_boat",
            Vec3::new(0.5, 64.0, 0.5),
            Vec3::default(),
            [0.0; 2],
            (false, 0.0),
            boat_uuid,
            None,
            Some(&[Some(sword.clone())]),
        )
    });
    guest.saved = Some(Tag::compound([(
        "RootVehicle",
        Tag::compound([
            ("Attach", Tag::IntArray(boat_uuid.to_vec())),
            ("Entity", boat),
        ]),
    )]));
    let mut view = host.census_view(&maximum);
    view.player(&mut guest, true, false);
    view.saved_vehicle(&mut guest);
    let held = view.finish();
    assert_eq!(held.len(), 1);
    assert!(held[0].id.same_id(sword.stack_id));
    assert!(playerdata::save_disk(&guest, dir.path(), true));
    host.census(1, Pass::Save, PLAYER_FILE, &held);
    host.census(1, Pass::Unload, PLAYER_FILE, &held);
    assert!(!format!("{:?}", playerdata::player_tag(&guest)).contains("horizon:stack_id"));

    let mut restored = new_guest(1, PLAYER);
    assert!(playerdata::load_disk(
        &mut restored,
        dir.path(),
        &Default::default(),
        true
    ));
    let mut view = host.census_view(&maximum);
    view.saved_vehicle(&mut restored);
    let cargo = view.finish();
    assert!(cargo[0].id.same_id(sword.stack_id));
    host.census(2, Pass::Load, PLAYER_FILE, &cargo);
    // The vehicle is now reconstructed under the entity chunk, whose
    // last snapshot predates the player's login.
    let chunk = Place::EntityChunk {
        dim: 0,
        cx: 0,
        cz: 0,
    };
    let unrelated = held_for_chunk(&mut host);
    host.census(1, Pass::Save, chunk, &unrelated);
    let mut group = unrelated;
    group.extend(cargo);
    host.census(3, Pass::Load, chunk, &group);
    let mut alerts = Vec::new();
    sink.alerts(&mut alerts);
    assert!(alerts.is_empty(), "{alerts:?}");
}
