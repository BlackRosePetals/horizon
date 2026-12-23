//! `OverworldGenerator::sibling`: generators over one level that share its samplers, tables and
//! caches generate what generators built from scratch do, and keep their structure starts apart.
use super::*;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};

/// The worldgen data the tests read, as `HORIZON_TEST_RESOURCES` prepares it.
fn prepared_data() -> Arc<GeneratorData> {
    let root = crate::test_prepared::mandatory_prepared_root("worldgen/world_presets.json");
    let registry: &'static BlockRegistry = Box::leak(Box::new(
        crate::level::data::load_registry(&root).expect("registry"),
    ));
    GeneratorData::load(&root.join("worldgen"), registry).expect("worldgen data")
}

fn generator(data: &Arc<GeneratorData>, seed: i64) -> OverworldGenerator {
    OverworldGenerator::for_dimension(
        data.clone(),
        seed,
        "minecraft:normal",
        "minecraft:overworld",
    )
    .expect("generator")
}

/// What a far-decoration batch is (`vanillagen::lod::decorated_batch`, which this follows): the
/// `size` x `size` chunks at `origin`, terrain generated with a two-chunk border, every chunk
/// decorated over its 3x3, each target read out after its last neighbour decorated. The digest of
/// each target chunk covers every block, biome cell and block entity position.
const SIZE: i32 = 4;
fn batch(worker: &mut GeneratorWorker, origin: (i32, i32)) -> BTreeMap<(i32, i32), u64> {
    use super::super::decoration_order::vanilla_order;
    worker.forget_structure_starts();
    let mut chunks = FxHashMap::default();
    for dx in -2..SIZE + 2 {
        for dz in -2..SIZE + 2 {
            let key = (origin.0 + dx, origin.1 + dz);
            chunks.insert(
                key,
                worker
                    .generate_proto(ChunkPos::new(key.0, key.1))
                    .expect("proto"),
            );
        }
    }
    let mut remaining: FxHashMap<_, u8> = (0..SIZE)
        .flat_map(|x| (0..SIZE).map(move |z| ((origin.0 + x, origin.1 + z), 9)))
        .collect();
    let center = (origin.0 + SIZE / 2, origin.1 + SIZE / 2);
    let mut digests = BTreeMap::new();
    for (x, z) in vanilla_order(center, SIZE / 2)
        .into_iter()
        .filter(|&(x, z)| {
            x >= origin.0 - 1 && x <= origin.0 + SIZE && z >= origin.1 - 1 && z <= origin.1 + SIZE
        })
    {
        let mut region: [ProtoChunk; 9] = std::array::from_fn(|i| {
            chunks
                .remove(&(x + i as i32 % 3 - 1, z + i as i32 / 3 - 1))
                .expect("neighbourhood")
        });
        worker.decorate(&mut region).expect("decorate");
        for chunk in region {
            let pos = chunk.position();
            chunks.insert((pos.x, pos.z), chunk);
        }
        for dx in -1..=1 {
            for dz in -1..=1 {
                let key = (x + dx, z + dz);
                if let Some(left) = remaining.get_mut(&key) {
                    *left -= 1;
                    if *left == 0 {
                        digests.insert(key, digest(&chunks[&key]));
                    }
                }
            }
        }
    }
    digests
}

fn digest(chunk: &ProtoChunk) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let (min, height) = (chunk.terrain.min_y(), chunk.terrain.height());
    for y in min..min + height {
        for z in 0..16 {
            for x in 0..16 {
                chunk.block(x, y, z).hash(&mut hasher);
            }
        }
    }
    for y in (min..min + height).step_by(4) {
        for z in (0..16).step_by(4) {
            for x in (0..16).step_by(4) {
                chunk.biome_id_at(x, y, z).hash(&mut hasher);
            }
        }
    }
    let mut entities: Vec<_> = chunk
        .block_entities
        .iter()
        .map(|(position, _)| format!("{position:?}"))
        .collect();
    entities.sort();
    entities.hash(&mut hasher);
    hasher.finish()
}

/// The batches the tests decorate: fixed positions under fixed seeds, chosen where seed 1234 has
/// trial chambers, mineshafts and shipwrecks (starts with pieces that place once), two of them
/// side by side so their halos overlap.
const SEEDS: [i64; 2] = [1234, 4321];
const ORIGINS: [(i32, i32); 7] = [
    (0, -16),
    (4, -16),
    (4, -4),
    (-8, -24),
    (0, 20),
    (4, 12),
    (-24, 8),
];

/// Far decoration threads that take siblings of one generator build the same chunks as threads
/// that each build a generator, whatever the order and the overlap: the starts a thread decorates
/// with are its own, and the caches they share hold only what the seed and the position decide.
#[test]
#[ignore = "daily"]
fn siblings_decorate_what_separately_built_generators_do() {
    let data = prepared_data();
    for seed in SEEDS {
        let reference: Vec<_> = ORIGINS
            .iter()
            .map(|&origin| batch(&mut generator(&data, seed).worker(), origin))
            .collect();
        // What the unchanged engine makes of the same batches (the digest line is the same on it).
        let mut fold = std::collections::hash_map::DefaultHasher::new();
        reference.iter().for_each(|digests| digests.hash(&mut fold));
        eprintln!("DIGEST seed {seed}: {:016x}", fold.finish());
        assert!(
            reference.iter().map(BTreeMap::len).sum::<usize>()
                == ORIGINS.len() * (SIZE * SIZE) as usize,
            "every target chunk came out"
        );
        let template = generator(&data, seed);
        // Three threads on three siblings, each decorating every batch in its own order, so
        // the batches overlap in time and in the chunks they share the biome cache for.
        let orders: [[usize; 7]; 3] = [
            [0, 1, 2, 3, 4, 5, 6],
            [6, 5, 4, 3, 2, 1, 0],
            [3, 6, 1, 4, 0, 5, 2],
        ];
        let results: Vec<Vec<(usize, BTreeMap<(i32, i32), u64>)>> = std::thread::scope(|scope| {
            let threads: Vec<_> = orders
                .iter()
                .map(|order| {
                    let sibling = template.sibling();
                    scope.spawn(move || {
                        let mut worker = sibling.worker();
                        order
                            .iter()
                            .map(|&i| (i, batch(&mut worker, ORIGINS[i])))
                            .collect()
                    })
                })
                .collect();
            threads.into_iter().map(|t| t.join().unwrap()).collect()
        });
        for thread in results {
            for (i, digests) in thread {
                assert_eq!(
                    digests, reference[i],
                    "seed {seed} batch {:?} differs from the generator built for it alone",
                    ORIGINS[i]
                );
            }
        }
        // The batches hold structure starts, so their one-shot flags were in play.
        let mut probe = template.sibling().worker();
        let starts: usize = ORIGINS
            .iter()
            .flat_map(|&(ox, oz)| {
                (0..SIZE).flat_map(move |dx| (0..SIZE).map(move |dz| (ox + dx, oz + dz)))
            })
            .map(|(x, z)| probe.structure_starts(ChunkPos::new(x, z)).len())
            .sum();
        eprintln!("seed {seed}: {starts} structure starts in the decorated batches");
        if seed == 1234 {
            assert!(starts >= 5, "the batches hold structures ({starts})");
        }
        // The same chunks again, from a thread that now finds every cache full.
        let mut worker = template.sibling().worker();
        for (i, &origin) in ORIGINS.iter().enumerate() {
            assert_eq!(batch(&mut worker, origin), reference[i], "warm caches");
        }
    }
}

/// The caches are the level's, the starts are not: what one sibling generates is in the cache
/// the next one reads, and each builds the structure starts of a chunk for itself.
#[test]
#[ignore = "daily"]
fn siblings_share_caches_and_keep_their_structure_starts() {
    let data = prepared_data();
    let template = generator(&data, 1234);
    let (a, b) = (template.sibling(), template.sibling());
    assert!(a.cache_census().biome_chunks == 0 && b.cache_census().biome_chunks == 0);
    let mut worker = a.worker();
    for dx in 0..3 {
        worker.generate_proto(ChunkPos::new(dx, 0)).unwrap();
    }
    let made = a.cache_census().biome_chunks;
    assert!(
        made >= 3,
        "a sibling's chunks fill the biome cache ({made})"
    );
    assert_eq!(
        b.cache_census().biome_chunks,
        made,
        "the next sibling reads that cache"
    );
    assert_eq!(template.cache_census().biome_chunks, made);
    // Chunks whose starts hold something, found by scanning: each sibling builds its own.
    let mut wa = a.worker();
    let mut wb = b.worker();
    let mut with_starts = 0;
    for x in -48..48 {
        for z in -48..48 {
            let pos = ChunkPos::new(x, z);
            let first = wa.structure_starts(pos);
            if first.is_empty() {
                continue;
            }
            with_starts += 1;
            let second = wb.structure_starts(pos);
            assert_eq!(first.len(), second.len());
            for (one, other) in first.iter().zip(&second) {
                assert_eq!(one.name, other.name);
                assert_eq!(one.bounding_box, other.bounding_box);
                assert!(
                    !Arc::ptr_eq(one, other),
                    "siblings must not share a start's pieces (one-shot placement flags)"
                );
            }
            let again = wa.structure_starts(pos);
            assert!(Arc::ptr_eq(&first[0], &again[0]), "a sibling keeps its own");
        }
    }
    assert!(with_starts > 0, "no structure start in the scanned area");
}
