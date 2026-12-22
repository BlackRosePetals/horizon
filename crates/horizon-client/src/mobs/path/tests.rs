use super::*;

#[test]
fn collision_subdivision_preserves_small_vanilla_boxes_and_bounds_pathological_ones() {
    // Minimum-scale silverfish, west candidate from (0.99, 70, 0.921591).
    let width = f64::from(0.4_f32 * 0.0625);
    let height = f64::from(0.3_f32 * 0.0625);
    let delta = Vec3::new(
        -1.0 - 0.99 + width / 2.0,
        height / 2.0,
        -0.921591 + width / 2.0,
    );
    let length = (delta.x * delta.x + delta.y * delta.y + delta.z * delta.z).sqrt();
    let size = (2.0 * width + height) / 3.0;
    assert_eq!((length / size).ceil() as i32, 95);
    assert_eq!(collision_steps(length, size), 95);
    assert_eq!(collision_steps(1.0, 1e-30), 16_384);
    assert_eq!(collision_steps(1.0, f64::from(f32::from_bits(1))), 16_384);
    // Vanilla-size boxes keep the original formula, even above the work cap.
    let boundary = 1.0_f64 / 64.0;
    let below = f64::from_bits(boundary.to_bits() - 1);
    let above = f64::from_bits(boundary.to_bits() + 1);
    for size in [boundary, above] {
        assert_eq!(collision_steps(512.0, size), (512.0 / size).ceil() as i32);
    }
    assert_eq!(collision_steps(512.0, below), 16_384);
    // Pin both sides of the exact sub-vanilla work limit.
    assert_eq!(collision_steps(16_383.0 / 128.0, 1.0 / 128.0), 16_383);
    assert_eq!(collision_steps(16_383.5 / 128.0, 1.0 / 128.0), 16_384);
    assert_eq!(collision_steps(16_384.5 / 128.0, 1.0 / 128.0), 16_384);
    for size in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(collision_steps(1.0, size), 1);
    }
}

#[test]
fn swim_cells_only_check_below_for_missing_fluid() {
    use std::cell::Cell;

    let below_reads = Cell::new(0);
    let below_water = || {
        below_reads.set(below_reads.get() + 1);
        true
    };
    assert_eq!(swim_cell_type(Fluid::Water, below_water, || false), None);
    assert_eq!(below_reads.get(), 0);

    assert_eq!(
        swim_cell_type(Fluid::None, below_water, || true),
        Some(PathType::Breach)
    );
    assert_eq!(below_reads.get(), 1);

    assert_eq!(
        swim_cell_type(Fluid::None, || false, || panic!("not queried")),
        Some(PathType::Blocked)
    );
    assert_eq!(
        swim_cell_type(
            Fluid::Lava,
            || panic!("not queried"),
            || panic!("not queried")
        ),
        Some(PathType::Blocked)
    );
    assert_eq!(below_reads.get(), 1);
}

fn node(x: i32, y: i32, z: i32) -> PathNode {
    PathNode {
        x,
        y,
        z,
        kind: PathType::Open,
    }
}

fn path(nodes: Vec<PathNode>) -> Path {
    Path {
        nodes,
        next: 0,
        target: [0, 0, 0],
        dist_to_target: 0.0,
        reached: true,
    }
}

/// `PathNavigation.trimPath`: the node standing on a cauldron moves onto its
/// rim, and the node after it follows when it is not above the cauldron.
#[test]
fn a_node_on_a_cauldron_is_raised_onto_its_rim() {
    let mut p = path(vec![
        node(0, 63, 0),
        node(1, 63, 0),
        node(2, 63, 0),
        node(2, 66, 0),
    ]);
    p.raise_cauldron_nodes(|x, y, _| x == 2 && y == 63);
    assert_eq!(p.nodes[0], node(0, 63, 0), "a plain node keeps its height");
    assert_eq!(p.nodes[1], node(1, 63, 0));
    assert_eq!(
        p.nodes[2],
        node(2, 64, 0),
        "the cauldron node is raised one block"
    );
    assert_eq!(
        p.nodes[3],
        node(2, 66, 0),
        "a node above the cauldron is left alone"
    );
    assert_eq!(p.target, [0, 0, 0], "the requested target does not move");
}

/// The node after a cauldron is raised with it unless it is above it, so a
/// route that steps off a cauldron does not drop back into the block.
#[test]
fn the_node_after_a_cauldron_follows_it_up() {
    let mut p = path(vec![node(0, 63, 0), node(1, 63, 0)]);
    p.raise_cauldron_nodes(|_, y, _| y == 63);
    // The closure still reports the original height, as the block under the
    // raised node is the cauldron itself.
    assert_eq!(p.nodes, vec![node(0, 64, 0), node(1, 64, 0)]);
}

/// A path with no cauldron under it is not touched.
#[test]
fn a_path_without_cauldrons_is_unchanged() {
    let nodes = vec![node(0, 64, 0), node(1, 64, 0), node(1, 65, 0)];
    let mut p = path(nodes.clone());
    p.raise_cauldron_nodes(|_, _, _| false);
    assert_eq!(p.nodes, nodes);
}

fn reference_reduce_bb(
    raw: &[PathType],
    current: PathType,
    entity_width: i32,
    malus: impl Fn(PathType) -> f32,
) -> PathType {
    let mut types = Vec::with_capacity(4);
    for &t in raw {
        if !types.contains(&t) {
            types.push(t);
        }
    }
    types.sort_by_key(|t| *t as u8);
    if types.len() == 1 {
        return types[0];
    }
    if types.contains(&PathType::Fence) {
        return PathType::Fence;
    }
    if types.contains(&PathType::UnpassableRail) {
        return PathType::UnpassableRail;
    }
    let mut highest = PathType::Blocked;
    let mut highest_malus = malus(highest);
    for &t in &types {
        let m = malus(t);
        if m < 0.0 {
            return t;
        }
        if m >= highest_malus {
            highest_malus = m;
            highest = t;
        }
    }
    if entity_width > 1 {
        let cheaper = malus(current) < highest_malus;
        if cheaper && malus(PathType::BigMobsCloseToDanger) < highest_malus {
            PathType::BigMobsCloseToDanger
        } else {
            highest
        }
    } else if current == PathType::Open && highest != PathType::Open && highest_malus == 0.0 {
        PathType::Open
    } else {
        highest
    }
}

#[test]
fn bitmask_within_bb_matches_reference_enum_set_for_all_combinations() {
    let malus_profiles: [fn(PathType) -> f32; 3] = [
        PathType::malus,
        |t: PathType| match t {
            PathType::Water => 0.0,
            PathType::Walkable => 6.0,
            PathType::WaterBorder => 4.0,
            _ => t.malus(),
        },
        |t: PathType| match t {
            PathType::Open | PathType::Walkable => 0.0,
            PathType::BigMobsCloseToDanger => 2.0,
            PathType::WaterBorder | PathType::FireInNeighbor => 8.0,
            PathType::DamagingInNeighbor => 8.0,
            _ => t.malus(),
        },
    ];
    let check = |raw: &[PathType], current: PathType, width: i32, malus: fn(PathType) -> f32| {
        let mask = raw.iter().fold(0u32, |acc, &t| acc | (1u32 << (t as u8)));
        let want = reference_reduce_bb(raw, current, width, malus);
        let got = resolve_bb_mask(mask, || current, width, malus);
        assert_eq!(got, want, "raw={raw:?} current={current:?} width={width}");
    };
    // Empty bounding box edge case.
    for width in [1, 2] {
        for malus in malus_profiles {
            check(&[], PathType::Open, width, malus);
            check(&[], PathType::Walkable, width, malus);
        }
    }
    // All 27 singletons (with duplicate inputs) and early-return laziness check.
    for &t in &PathType::ALL {
        let mask = 1u32 << (t as u8);
        assert_eq!(
            resolve_bb_mask(
                mask,
                || panic!("singleton mask must not query current"),
                1,
                PathType::malus
            ),
            t
        );
        for width in [1, 2] {
            for malus in malus_profiles {
                check(&[t], t, width, malus);
                check(&[t, t], t, width, malus);
            }
        }
    }
    // All 27x27 pairs across both normal and big-mob widths and all malus profiles.
    for &a in &PathType::ALL {
        for &b in &PathType::ALL {
            for width in [1, 2] {
                for malus in malus_profiles {
                    check(&[a, b], a, width, malus);
                    check(&[a, b], PathType::Open, width, malus);
                }
            }
        }
    }
    // Deterministic pseudo-random multi-element subsets (size 2..=6).
    let mut seed: u64 = 0x5EED_CAFE_1234_5678;
    let mut next = || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) as usize
    };
    let mut sample = Vec::with_capacity(6);
    for _ in 0..500 {
        sample.clear();
        let len = 2 + (next() % 5);
        for _ in 0..len {
            sample.push(PathType::ALL[next() % PathType::COUNT]);
        }
        let current = sample[0];
        for width in [1, 2] {
            for malus in malus_profiles {
                check(&sample, current, width, malus);
            }
        }
    }
}

#[test]
fn fire_tag_classification_handles_vanilla_empty_and_custom_tags() {
    let empty_map = HashMap::new();
    assert!(matches!(FireTag::of(&empty_map), FireTag::Empty));

    let mut tags = HashMap::new();
    tags.insert("minecraft:fire".to_owned(), HashSet::new());
    assert!(matches!(FireTag::of(&tags), FireTag::Empty));

    let vanilla: HashSet<String> = ["minecraft:fire", "minecraft:soul_fire"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    tags.insert("minecraft:fire".to_owned(), vanilla);
    assert!(matches!(FireTag::of(&tags), FireTag::Vanilla));

    let partial: HashSet<String> = ["minecraft:fire"].into_iter().map(str::to_owned).collect();
    tags.insert("minecraft:fire".to_owned(), partial);
    assert!(matches!(FireTag::of(&tags), FireTag::Custom { .. }));

    let superset: HashSet<String> = ["minecraft:fire", "minecraft:soul_fire", "minecraft:stone"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    tags.insert("minecraft:fire".to_owned(), superset);
    assert!(matches!(FireTag::of(&tags), FireTag::Custom { .. }));

    let replaced: HashSet<String> = ["minecraft:fire", "minecraft:stone"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    tags.insert("minecraft:fire".to_owned(), replaced);
    assert!(matches!(FireTag::of(&tags), FireTag::Custom { .. }));
}

#[test]
fn stack_neighbors_buffer_preserves_order_and_capacity() {
    let mut neighbors = Neighbors::new();
    assert!(neighbors.as_slice().is_empty());
    // Fly evaluator pushes at most 26 neighbours; stack buffer holds 32.
    for i in 0..32u32 {
        neighbors.push(i * 3 + 1);
    }
    assert_eq!(neighbors.as_slice().len(), 32);
    for (idx, &val) in neighbors.as_slice().iter().enumerate() {
        assert_eq!(val, idx as u32 * 3 + 1);
    }
    neighbors.clear();
    assert!(neighbors.as_slice().is_empty());
    neighbors.push(42);
    assert_eq!(neighbors.as_slice(), &[42]);
}

fn reference_check_neighbours(w: &MobWorld<'_>, x: i32, y: i32, z: i32, t: PathType) -> PathType {
    for dx in -1..=1 {
        for dy in -1..=1 {
            for dz in -1..=1 {
                if dx == 0 && dz == 0 {
                    continue;
                }
                let pos = [
                    x.saturating_add(dx),
                    y.saturating_add(dy),
                    z.saturating_add(dz),
                ];
                let state = w.world.block(pos[0], pos[1], pos[2]);
                let own = w.path_type_from_state(pos[0], pos[1], pos[2]);
                let facts = w.facts.get(state);
                let default = if facts.name.as_ref() == "minecraft:sweet_berry_bush" {
                    Some(PathType::DamagingInNeighbor)
                } else if data::vanilla_burning_block(
                    &facts.name,
                    facts.emission > 0,
                    w.has_tag("minecraft:fire", &facts.name),
                ) {
                    Some(PathType::FireInNeighbor)
                } else {
                    None
                };
                if let Some(adjacent) = default {
                    return adjacent;
                }
                // With no positional hooks vanilla uses the neighbour's
                // WATER path type below, not water in a waterlogged solid.
                if facts.fluid == Fluid::Modded {
                    return PathType::WaterBorder;
                }
                if let Some(adjacent) = data::vanilla_adjacent(own) {
                    return adjacent;
                }
            }
        }
    }
    t
}

fn test_path_mob(position: Vec3, width: f32, height: f32) -> PathMob {
    PathMob {
        position,
        width,
        height,
        on_ground: true,
        in_water: false,
        max_up_step: 0.6,
        max_fall_distance: 3,
        malus: [None; PATH_TYPES],
        can_float: true,
        can_open_doors: false,
        can_pass_doors: true,
        can_walk_over_fences: false,
        stands_on_lava: false,
        home: None,
    }
}

/// `Warden.createNavigation`: its path finder walks a staircase of eight
/// one-block steps on eight blocks of `walkedDistance`, so a 10-block
/// path limit reaches the top; the shared finder walks it on 8·√2 ≈ 11.3.
#[test]
#[ignore = "daily"]
fn horizontal_step_cost_leaves_a_climbs_height_out_of_the_walked_distance() {
    let ran = crate::mobs::world::with_built_test_world(
        &[],
        |world, registry| {
            world
                .chunks
                .insert((0, 0), std::sync::Arc::new(Chunk::empty(0, 0)));
            let stone = registry.default_state("minecraft:stone").unwrap();
            for x in 0..=12 {
                for z in 0..=4 {
                    world.set(x, 64, z, stone).unwrap();
                }
            }
            // Columns rising one block a step along x = 3..=10.
            for step in 1..=8 {
                for y in 65..65 + step {
                    world.set(2 + step, y, 2, stone).unwrap();
                }
            }
        },
        |w, _| {
            let mob = test_path_mob(Vec3::new(2.5, 65.0, 2.5), 0.6, 1.8);
            let top = [[10, 73, 2]];
            let find = |horizontal: bool| {
                Finder::new(w, &mob, Evaluator::Walk)
                    .horizontal_step_cost(horizontal)
                    .find(&top, 10.0, 0, 512)
            };
            let shared = find(false).expect("a partial path");
            assert!(!shared.reached, "3D steps walk past the 10-block limit");
            let warden = find(true).expect("a path");
            assert!(warden.reached, "horizontal steps stay inside the limit");
            assert_eq!(warden.nodes.last().map(|n| [n.x, n.y, n.z]), Some(top[0]));
        },
    );
    assert!(
        ran,
        "prepared vanilla test resources required for daily test"
    );
}

/// `Creaking.HomeNodeEvaluator`: a path stops 32 blocks from the heart,
/// but a creaking already past that line may still walk back towards it.
#[test]
#[ignore = "daily"]
fn a_heart_bound_path_stays_within_32_blocks_of_the_heart() {
    let ran = crate::mobs::world::with_built_test_world(
        &[],
        |world, registry| {
            for cx in -1..=3 {
                for cz in -1..=0 {
                    world
                        .chunks
                        .insert((cx, cz), std::sync::Arc::new(Chunk::empty(cx, cz)));
                }
            }
            let stone = registry.default_state("minecraft:stone").unwrap();
            for x in -2..=48 {
                for z in -2..=2 {
                    world.set(x, 64, z, stone).unwrap();
                }
            }
        },
        |w, _| {
            let home = [0, 65, 0];
            let dist_sqr = |n: &PathNode| {
                let (dx, dy, dz) = (n.x - home[0], n.y - home[1], n.z - home[2]);
                dx * dx + dy * dy + dz * dz
            };
            let free = test_path_mob(Vec3::new(25.5, 65.0, 0.5), 0.9, 2.7);
            let mut bound = free.clone();
            bound.home = Some(home);

            let unbound = Finder::new(w, &free, Evaluator::Walk).find(&[[40, 65, 0]], 32.0, 0, 560);
            assert!(
                unbound.is_some_and(|p| p.reached),
                "without a heart the creaking reaches x = 40"
            );

            let path = Finder::new(w, &bound, Evaluator::Walk)
                .find(&[[40, 65, 0]], 32.0, 0, 560)
                .expect("a partial path towards the target");
            assert!(!path.reached, "x = 40 is 40 blocks from the heart");
            let end = path.end().unwrap();
            // The body's box is checked too (`getPathTypeWithinMobBB`):
            // at x = 32 the block above the feet is 1025 from the heart.
            assert_eq!(
                (end.x, end.y, end.z),
                (31, 65, 0),
                "the path ends at the 32-block line"
            );
            assert!(path.nodes.iter().all(|n| dist_sqr(n) <= 1024));

            let mut outside = bound.clone();
            outside.position = Vec3::new(36.5, 65.0, 0.5);
            let back = Finder::new(w, &outside, Evaluator::Walk).find(&[[20, 65, 0]], 32.0, 0, 560);
            assert!(
                back.is_some_and(|p| p.reached),
                "past the line it may still walk back to the heart"
            );
        },
    );
    assert!(
        ran,
        "prepared vanilla test resources required for daily test"
    );
}

/// `FlyNodeEvaluator.iteratePathfindingStartNodeCandidatePositions`: a bee
/// (0.7 x 0.6) that can't start in the water it sits in starts from the first
/// of up to 10 random blocks of its grown box (3 x 3 x 3 here) it can start
/// at, drawn x, y, z from its own random; a large flyer draws nothing.
#[test]
#[ignore = "daily"]
fn a_small_flyer_in_water_starts_from_a_random_block_of_its_grown_box() {
    use horizon_core::random::LegacyRandom;
    let build = |world: &mut crate::world::World,
                 registry: &horizon_world::registry::BlockRegistry| {
        for cx in -1..=0 {
            for cz in -1..=0 {
                world
                    .chunks
                    .insert((cx, cz), std::sync::Arc::new(Chunk::empty(cx, cz)));
            }
        }
        let water = registry.default_state("minecraft:water").unwrap();
        // Water fills the box's two lower layers; only y = 66 is open.
        for x in -1..=1 {
            for y in 64..=65 {
                for z in -1..=1 {
                    world.set(x, y, z, water).unwrap();
                }
            }
        }
    };
    let ran = crate::mobs::world::with_built_test_world(&[], build, |w, _| {
        let mut bee = test_path_mob(Vec3::new(0.5, 65.0, 0.5), 0.7, 0.6);
        bee.can_float = false;
        bee.malus[PathType::Water as usize] = Some(-1.0);
        for seed in [1_i64, 42, 2026] {
            // BlockPos.randomBetweenClosed over (-1, 64, -1)..=(1, 66, 1).
            let mut reference = LegacyRandom::new(seed);
            let mut expected = None;
            for _ in 0..10 {
                let x = -1 + reference.next_int_bound(3).unwrap();
                let y = 64 + reference.next_int_bound(3).unwrap();
                let z = -1 + reference.next_int_bound(3).unwrap();
                if y == 66 {
                    expected = Some((x, y, z));
                    break;
                }
            }
            let mut random = EntityRandom::own(LegacyRandom::new(seed));
            let mut finder = Finder::new(w, &bee, Evaluator::Fly).with_random(&mut random);
            let start = finder.start().unwrap();
            let node = &finder.nodes[start as usize];
            let start = (node.x, node.y, node.z);
            drop(finder);
            // No open candidate in 10 draws: the block it is in.
            assert_eq!(start, expected.unwrap_or((0, 65, 0)), "seed {seed}");
            assert_eq!(random.next_long(), reference.next_long(), "seed {seed}");
        }
        // A box averaging 1 or more tries its corners and draws nothing.
        let big = PathMob {
            malus: bee.malus,
            ..test_path_mob(Vec3::new(0.5, 65.0, 0.5), 1.0, 1.0)
        };
        let mut random = EntityRandom::own(LegacyRandom::new(7));
        let mut finder = Finder::new(w, &big, Evaluator::Fly).with_random(&mut random);
        finder.start().unwrap();
        drop(finder);
        assert_eq!(random.next_long(), LegacyRandom::new(7).next_long());
    });
    assert!(
        ran,
        "prepared vanilla test resources required for daily test"
    );
}

#[test]
#[ignore = "daily"]
fn astar_and_check_neighbours_match_reference_across_hazards_chunks_and_evaluators() {
    let build_scene = |enable_cache: bool| {
        move |world: &mut crate::world::World, registry: &horizon_world::registry::BlockRegistry| {
            if enable_cache {
                world.enable_path_type_cache();
            }
            for cx in -1..=1 {
                for cz in -1..=1 {
                    world
                        .chunks
                        .insert((cx, cz), std::sync::Arc::new(Chunk::empty(cx, cz)));
                }
            }
            let st = |name: &str| registry.default_state(name).unwrap();
            let stone = st("minecraft:stone");
            let water = st("minecraft:water");
            let lava = st("minecraft:lava");
            let fire = st("minecraft:fire");
            let soul_fire = st("minecraft:soul_fire");
            let magma = st("minecraft:magma_block");
            let berry = st("minecraft:sweet_berry_bush");
            let cactus = st("minecraft:cactus");
            let fence = st("minecraft:oak_fence");
            let door = st("minecraft:oak_door");
            let rail = st("minecraft:rail");
            let campfire_lit = st("minecraft:campfire");
            let campfire_unlit = (0..registry.len())
                .find_map(|i| {
                    let id = BlockStateId(i as u32);
                    let s = registry.state(id)?;
                    (s.name == "minecraft:campfire"
                        && s.properties.get("lit").map(String::as_str) == Some("false"))
                    .then_some(id)
                })
                .unwrap_or(stone);

            // Floor spanning chunk boundaries (-4..=20, -4..=20) at y = 64.
            for x in -4..=20 {
                for z in -4..=20 {
                    world.set(x, 64, z, stone).unwrap();
                }
            }
            // Obstacle wall with a gap crossing the x=16 chunk boundary.
            for z in -2..=12 {
                if z != 10 {
                    world.set(8, 65, z, stone).unwrap();
                    world.set(8, 66, z, stone).unwrap();
                }
            }
            // Hazards and special path types.
            world.set(3, 64, 3, magma).unwrap();
            world.set(5, 65, 2, fire).unwrap();
            world.set(5, 65, 5, soul_fire).unwrap();
            world.set(6, 65, 7, berry).unwrap();
            world.set(2, 65, 9, cactus).unwrap();
            world.set(12, 64, 4, lava).unwrap();
            world.set(14, 65, 6, campfire_lit).unwrap();
            world.set(15, 65, 6, campfire_unlit).unwrap();
            world.set(16, 65, 2, fence).unwrap();
            world.set(16, 65, 4, door).unwrap();
            world.set(0, 65, 0, rail).unwrap();
            world.set(1, 65, 0, rail).unwrap();
            // Water pool for swim/amphibious checks.
            for x in -3..=2 {
                for z in -3..=2 {
                    world.set(x, 64, z, water).unwrap();
                    world.set(x, 63, z, water).unwrap();
                    world.set(x, 62, z, stone).unwrap();
                }
            }
        }
    };

    let mut cached_paths: Vec<Option<Path>> = Vec::new();
    let mut uncached_paths: Vec<Option<Path>> = Vec::new();
    for (enable_cache, out) in [(true, &mut cached_paths), (false, &mut uncached_paths)] {
        let ran =
            crate::mobs::world::with_built_test_world(&[], build_scene(enable_cache), |w, _| {
                // 1. Differential check of check_neighbours & Finder::block across chunk boundaries
                //    (including unloaded chunk border at x = 31..33).
                let probe_mob = test_path_mob(Vec3::new(0.5, 65.0, 0.5), 0.6, 1.8);
                let probe_finder = Finder::new(w, &probe_mob, Evaluator::Walk);
                for x in -4..=19 {
                    for z in -4..=19 {
                        assert_eq!(
                            probe_finder.block(x, 64, z),
                            w.world.block(x, 64, z),
                            "chunk cursor mismatch at ({x}, 64, {z})"
                        );
                        assert_eq!(
                            w.check_neighbours(x, 65, z, PathType::Walkable),
                            reference_check_neighbours(w, x, 65, z, PathType::Walkable),
                            "check_neighbours mismatch at ({x}, 65, {z})"
                        );
                        assert_eq!(
                            probe_finder.walk_path_type(x, 65, z),
                            w.path_type_static(x, 65, z),
                            "Finder::walk_path_type mismatch at ({x}, 65, {z})"
                        );
                    }
                }
                // Unloaded chunk cursor parity.
                for x in 31..=34 {
                    assert_eq!(probe_finder.block(x, 65, 0), w.world.block(x, 65, 0));
                }

                // 2. Differential check under empty and custom #minecraft:fire tags.
                let empty_tags = HashMap::new();
                let mut w_empty = w.clone();
                w_empty.block_tags = &empty_tags;
                let mut custom_tags = HashMap::new();
                custom_tags.insert(
                    "minecraft:fire".to_owned(),
                    ["minecraft:stone"].into_iter().map(str::to_owned).collect(),
                );
                let mut w_custom = w.clone();
                w_custom.block_tags = &custom_tags;
                for (x, z) in [(4, 2), (4, 5), (6, 7), (14, 6), (15, 6), (10, 10)] {
                    assert_eq!(
                        w_empty.check_neighbours(x, 65, z, PathType::Walkable),
                        reference_check_neighbours(&w_empty, x, 65, z, PathType::Walkable)
                    );
                    assert_eq!(
                        w_custom.check_neighbours(x, 65, z, PathType::Walkable),
                        reference_check_neighbours(&w_custom, x, 65, z, PathType::Walkable)
                    );
                }

                // Replace a tag in place, keeping its size and the same
                // block facts. Each search must see only the current set.
                for name in ["minecraft:oak_fence", "minecraft:air", "minecraft:stone"] {
                    let names = custom_tags.get_mut("minecraft:fire").unwrap();
                    names.clear();
                    names.insert(name.to_owned());
                    let mut view = w.clone();
                    view.block_tags = &custom_tags;
                    let finder = Finder::new(&view, &probe_mob, Evaluator::Walk);
                    for (x, z) in [(15, 2), (10, 10), (15, 2)] {
                        assert_eq!(
                            finder.walk_path_type(x, 65, z),
                            reference_check_neighbours(&view, x, 65, z, PathType::Walkable)
                        );
                    }
                    // All property variants, colliding IDs and unknown
                    // states (which have air's facts) use the name oracle.
                    let ids = (0..view.facts.states.len() as u32).chain([u32::MAX, 0, u32::MAX]);
                    for id in ids {
                        let state = BlockStateId(id);
                        let facts = view.facts.get(state);
                        let flags = data::adjacent_flags_for_facts(facts);
                        assert_eq!(
                            finder.fire_tag.contains(&view, state, flags),
                            view.has_tag("minecraft:fire", &facts.name),
                            "state {id} under fire tag [{name}]"
                        );
                    }
                }

                // 3. Multi-evaluator A* paths (including big mob, rail-on/off, door-open, and >4 targets).
                let walk_mob = test_path_mob(Vec3::new(0.5, 65.0, 5.5), 0.6, 1.8);
                let big_mob = test_path_mob(Vec3::new(0.5, 65.0, 5.5), 1.4, 2.7);
                let rail_mob = test_path_mob(Vec3::new(0.5, 65.0, 0.5), 0.6, 1.8);
                let mut door_mob = test_path_mob(Vec3::new(14.5, 65.0, 4.5), 0.6, 1.8);
                door_mob.can_open_doors = true;
                let mut swim_mob = test_path_mob(Vec3::new(-2.5, 63.0, -2.5), 0.6, 0.6);
                swim_mob.in_water = true;
                let fly_mob = test_path_mob(Vec3::new(0.5, 67.0, 0.5), 0.6, 0.6);

                out.push(Finder::new(w, &walk_mob, Evaluator::Walk).find(
                    &[[17, 65, 8]],
                    32.0,
                    0,
                    512,
                ));
                out.push(Finder::new(w, &big_mob, Evaluator::Walk).find(
                    &[[17, 65, 8]],
                    32.0,
                    0,
                    512,
                ));
                out.push(Finder::new(w, &rail_mob, Evaluator::Walk).find(
                    &[[2, 65, 0]],
                    16.0,
                    0,
                    256,
                ));
                out.push(Finder::new(w, &door_mob, Evaluator::Walk).find(
                    &[[18, 65, 4]],
                    16.0,
                    0,
                    256,
                ));
                out.push(
                    Finder::new(w, &swim_mob, Evaluator::Swim { breach: true }).find(
                        &[[1, 63, 1]],
                        16.0,
                        0,
                        256,
                    ),
                );
                out.push(
                    Finder::new(
                        w,
                        &swim_mob,
                        Evaluator::Amphibious {
                            prefers_shallow: true,
                        },
                    )
                    .find(&[[4, 65, 4]], 24.0, 0, 512),
                );
                out.push(Finder::new(w, &fly_mob, Evaluator::Fly).find(
                    &[[18, 68, 10]],
                    32.0,
                    0,
                    512,
                ));
                // Six targets force SmallVec<[Target; 4]> spill path.
                let six_targets = [
                    [17, 65, 8],
                    [18, 65, 8],
                    [17, 65, 9],
                    [18, 65, 9],
                    [17, 65, 10],
                    [18, 65, 10],
                ];
                out.push(Finder::new(w, &walk_mob, Evaluator::Walk).find(
                    &six_targets,
                    32.0,
                    0,
                    512,
                ));
            });
        assert!(
            ran,
            "prepared vanilla test resources required for daily test"
        );
    }
    assert_eq!(
        cached_paths, uncached_paths,
        "seqlock PathTypeCache must produce bit-exact identical paths to uncached search"
    );
    assert!(
        cached_paths[0].as_ref().is_some_and(|p| p.reached),
        "walk mob should navigate around the wall across the chunk boundary"
    );
    assert!(
        cached_paths[6].as_ref().is_some_and(|p| p.reached),
        "fly mob should reach across the maze"
    );
    assert!(
        cached_paths[7].as_ref().is_some_and(|p| p.reached),
        "multi-target (>4) query should reach a target"
    );
}

/// `AmphibiousNodeEvaluator.getNeighbors`: the shallow-swimming malus is
/// `y < level.getSeaLevel() - 10`, not the overworld's 63. In a flat world
/// (sea level -63) no water is deep, so a frog swims straight at y = 52;
/// at sea level 63 that straight route costs extra and the frog rises to
/// the shallow water at y = 53.
#[test]
#[ignore = "daily"]
fn a_frog_measures_deep_water_from_the_levels_sea_level() {
    let ran = crate::mobs::world::with_built_test_world(
        &[],
        |world, registry| {
            world
                .chunks
                .insert((0, 0), std::sync::Arc::new(Chunk::empty(0, 0)));
            let water = registry.default_state("minecraft:water").unwrap();
            // Open water, three deep, so every node is WATER rather than
            // WATER_BORDER: no block touches the water.
            for x in 0..7 {
                for y in 52..=54 {
                    world.set(x, y, 0, water).unwrap();
                }
            }
        },
        |w, types| {
            let frog = std::sync::Arc::new(types.types["minecraft:frog"].clone());
            let mut flat = (*w).clone();
            flat.sea_level = -63;
            let mut sea = (*w).clone();
            sea.sea_level = 63;

            let deep = |p: &Path| {
                p.nodes
                    .iter()
                    .filter(|n| n.kind == PathType::Water && n.y < 63 - 10)
                    .count()
            };

            let mut flat_frog =
                crate::mobs::Mob::new(1, frog.clone(), Vec3::new(0.5, 52.0, 0.5), 0.0);
            flat_frog.fluids.in_water = true;
            let path = flat_frog
                .create_path_to(&flat, [6, 52, 0], 0)
                .expect("the flat-world frog reaches the far side");
            assert_eq!(
                deep(&path),
                7,
                "at sea level -63 every water block is shallow, so the frog stays at y = 52: {path:?}"
            );
            assert!(
                path.nodes.iter().all(|n| n.y == 52),
                "the flat-world frog does not rise to the shallow water: {path:?}"
            );

            let mut sea_frog = crate::mobs::Mob::new(2, frog, Vec3::new(0.5, 52.0, 0.5), 0.0);
            sea_frog.fluids.in_water = true;
            let path = sea_frog
                .create_path_to(&sea, [6, 52, 0], 0)
                .expect("the sea-level-63 frog reaches the far side");
            assert_eq!(
                deep(&path),
                2,
                "at sea level 63 the frog rises into the shallow water and only its start and target stay deep: {path:?}"
            );
        },
    );
    assert!(
        ran,
        "prepared vanilla resources are needed for this daily test"
    );
}

/// `Finder::check_neighbours` reads no block of a section whose palette holds no state that
/// types a neighbour; the water one level above the section's top is in another section and
/// must still give the cells under it their border.
#[test]
#[ignore = "daily"]
fn a_section_without_hazards_still_sees_a_hazard_in_the_next_section() {
    let ran = crate::mobs::world::with_built_test_world(
        &[],
        |world, registry| {
            world.enable_path_type_cache();
            world
                .chunks
                .insert((0, 0), std::sync::Arc::new(Chunk::empty(0, 0)));
            let stone = registry.default_state("minecraft:stone").unwrap();
            let water = registry.default_state("minecraft:water").unwrap();
            // Sections cover y 64..=79 and 80..=95: a floor in each, and water in the upper.
            for x in 0..16 {
                for z in 0..16 {
                    world.set(x, 64, z, stone).unwrap();
                    world.set(x, 78, z, stone).unwrap();
                }
            }
            world.set(8, 80, 8, water).unwrap();
        },
        |w, _| {
            let mob = test_path_mob(Vec3::new(0.5, 65.0, 0.5), 0.6, 1.8);
            let finder = Finder::new(w, &mob, Evaluator::Walk);
            for y in [65, 79] {
                for x in 1..15 {
                    for z in 1..15 {
                        assert_eq!(
                            finder.walk_path_type(x, y, z),
                            w.path_type_static(x, y, z),
                            "({x}, {y}, {z})"
                        );
                    }
                }
            }
            // Independent of both paths: nothing touches the lower floor's neighbours, and the
            // water is the next section's, beside the cell above the upper floor.
            assert_eq!(finder.walk_path_type(3, 65, 3), PathType::Walkable);
            assert_eq!(finder.walk_path_type(7, 79, 7), PathType::WaterBorder);
            assert_eq!(finder.walk_path_type(5, 79, 5), PathType::Walkable);
        },
    );
    assert!(
        ran,
        "prepared vanilla resources are needed for this daily test"
    );
}

/// The world's path-type cache keeps an entry across a write that does not tell it
/// (`path_type_cache.rs`: raw writes do not clear it). Without hooks, a neighbour's type
/// comes from its state now, as vanilla reads it (it has no cache), so a retained
/// `Water` where the block is air no longer gives the cell a water border.
#[test]
#[ignore = "daily"]
fn a_retained_cache_entry_no_longer_outvotes_the_block_beside_a_cell() {
    let ran = crate::mobs::world::with_built_test_world(
        &[],
        |world, registry| {
            world.enable_path_type_cache();
            world
                .chunks
                .insert((0, 0), std::sync::Arc::new(Chunk::empty(0, 0)));
            let stone = registry.default_state("minecraft:stone").unwrap();
            let water = registry.default_state("minecraft:water").unwrap();
            let air = registry.default_state("minecraft:air").unwrap();
            for x in 0..16 {
                for z in 0..16 {
                    world.set(x, 64, z, stone).unwrap();
                }
            }
            // Water at (7, 64, 7) answered once, then a write that tells nothing makes it air.
            world.set(7, 64, 7, water).unwrap();
            let at = BlockPos::new(7, 64, 7);
            assert_eq!(
                world.cached_path_type(at, || PathType::Water),
                PathType::Water
            );
            world.set(7, 64, 7, air).unwrap();
        },
        |w, _| {
            assert_eq!(
                w.world
                    .cached_path_type(BlockPos::new(7, 64, 7), || PathType::Open),
                PathType::Water,
                "the entry is still there"
            );
            let air = w.world.block(7, 64, 7);
            assert_eq!(
                w.path_type_static(7, 64, 7),
                w.path_type_static_with_state(7, 64, 7, air),
                "both static entry points agree with no mob hooks"
            );
            // (8, 65, 8) has (7, 64, 7) among its neighbours and nothing else of note.
            assert_eq!(
                w.check_neighbours(8, 65, 8, PathType::Walkable),
                PathType::Walkable
            );
            let mob = test_path_mob(Vec3::new(8.5, 65.0, 8.5), 0.6, 1.8);
            let finder = Finder::new(w, &mob, Evaluator::Walk);
            assert_eq!(finder.walk_path_type(8, 65, 8), PathType::Walkable);
        },
    );
    assert!(
        ran,
        "prepared vanilla resources are needed for this daily test"
    );
}
