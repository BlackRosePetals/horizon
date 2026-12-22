use super::*;
use crate::worldgen::anchor::{VerticalAnchor, WorldGenerationContext};
use horizon_core::random::LegacyRandom;

struct BitsetSurface {
    possible_ids: Vec<u64>,
    biome_name: &'static str,
    biome_id: u32,
}
impl MaterialSurfaceQueries for BitsetSurface {
    fn possible_biome_ids(&self) -> Option<&[u64]> {
        Some(&self.possible_ids)
    }
    fn biome_index(&self, name: &str) -> Option<Option<u32>> {
        Some(match name {
            "minecraft:plains" => Some(0),
            "minecraft:desert" => Some(1),
            _ => None,
        })
    }
    fn biome(&mut self, _: BlockPos) -> Result<Option<Arc<str>>, MaterialRuleError> {
        Ok(Some(Arc::from(self.biome_name)))
    }
    fn biome_id(&mut self, _: BlockPos) -> Result<Option<u32>, MaterialRuleError> {
        Ok(Some(self.biome_id))
    }
    fn surface_depth(&mut self, _: i32, _: i32) -> i32 {
        0
    }
    fn surface_secondary(&mut self, _: i32, _: i32) -> f64 {
        0.0
    }
}

fn eval_band_rule<S: MaterialSurfaceQueries>(
    worker: &mut MaterialConditions<LegacyRandom, S>,
    variants: &mut SurfaceVariants,
    x: i32,
    y: i32,
    z: i32,
    gradient_x: i32,
) -> Option<BlockStateId> {
    worker.update_xz(x, z, gradient_x, 0);
    worker.update_y(1, 0, i32::MIN, y);
    let band = variants.band(y);
    let rule = worker.surface_variant(variants, band, true)?;
    worker
        .try_apply(rule.rule(), BlockPos::new(x, y, z))
        .unwrap()
}

#[test]
fn shared_surface_variants_reuse_borrowed_ids_and_isolate_revisions() {
    let generation = WorldGenerationContext::new(0, 64, 32);
    let root = LegacyRandom::new(7).fork_positional();
    let steep_block = BlockStateId(1);
    let plains_block = BlockStateId(2);
    let desert_block = BlockStateId(3);
    let rule = MaterialRule::Sequence(vec![
        MaterialRule::Condition {
            if_true: MaterialCondition::Steep,
            then_run: Box::new(MaterialRule::Block(steep_block)),
        },
        MaterialRule::Condition {
            if_true: MaterialCondition::Biome(vec!["minecraft:plains".into()]),
            then_run: Box::new(MaterialRule::Block(plains_block)),
        },
        MaterialRule::Condition {
            if_true: MaterialCondition::Biome(vec!["minecraft:desert".into()]),
            then_run: Box::new(MaterialRule::Block(desert_block)),
        },
    ]);

    let mut shared = None;
    // Pass 1: miss, populates cached entry for {plains, desert} with trailing zero word.
    let mut w1 = MaterialConditions::<LegacyRandom, _>::new(
        generation,
        root,
        BitsetSurface {
            possible_ids: vec![0b11, 0],
            biome_name: "minecraft:plains",
            biome_id: 0,
        },
    );
    let (mut v1, slot1) = w1.prepare_shared_surface(&rule, &mut shared).unwrap();
    // Steep triggers on gradient_x <= -4 || gradient_z >= 4.
    assert_eq!(
        eval_band_rule(&mut w1, &mut v1, 1, 20, 2, -5),
        Some(steep_block)
    );
    // Also evaluate a non-steep plains column so Biome(plains) caches `true`.
    assert_eq!(
        eval_band_rule(&mut w1, &mut v1, 2, 20, 2, 0),
        Some(plains_block)
    );
    // End pass 1 with Steep cached `true` as well.
    assert_eq!(
        eval_band_rule(&mut w1, &mut v1, 1, 20, 2, -5),
        Some(steep_block)
    );
    w1.finish_shared_surface(&mut shared, v1, slot1);
    assert_eq!(shared.as_ref().unwrap().cached.len(), 1);
    assert_eq!(
        shared.as_ref().unwrap().cached[0].possible_ids.as_ref(),
        &[0b11]
    );

    // Pass 2: cache hit with same bitset; non-steep + desert must not see stale steep/plains cache.
    let mut w2 = MaterialConditions::<LegacyRandom, _>::new(
        generation,
        root,
        BitsetSurface {
            possible_ids: vec![0b11],
            biome_name: "minecraft:desert",
            biome_id: 1,
        },
    );
    let (mut v2, slot2) = w2.prepare_shared_surface(&rule, &mut shared).unwrap();
    assert_eq!(
        eval_band_rule(&mut w2, &mut v2, 1, 20, 2, 0),
        Some(desert_block)
    );
    w2.finish_shared_surface(&mut shared, v2, slot2);
    assert_eq!(shared.as_ref().unwrap().cached.len(), 1);

    // Pass 3: second cache hit after positive `next_revision` advance; non-steep + plains
    // at the same coordinates must not see pass 2's cached desert result.
    let mut w3 = MaterialConditions::<LegacyRandom, _>::new(
        generation,
        root,
        BitsetSurface {
            possible_ids: vec![0b11],
            biome_name: "minecraft:plains",
            biome_id: 0,
        },
    );
    let (mut v3, slot3) = w3.prepare_shared_surface(&rule, &mut shared).unwrap();
    assert_eq!(
        eval_band_rule(&mut w3, &mut v3, 1, 20, 2, 0),
        Some(plains_block)
    );
    w3.finish_shared_surface(&mut shared, v3, slot3);
    assert_eq!(shared.as_ref().unwrap().cached.len(), 1);
}

#[test]
fn shared_surface_variants_drop_entries_exceeding_size_budget() {
    let generation = WorldGenerationContext::new(0, 256, 64);
    let root = LegacyRandom::new(11).fork_positional();
    // Build many distinct vertical gradient bands combined with undecided
    // conditions so visiting bands pushes retained_cost() over VARIANT_ENTRY_BUDGET.
    let mut children = Vec::new();
    for band in 0..80_i32 {
        let y = band * 2;
        children.push(MaterialRule::Condition {
            if_true: MaterialCondition::VerticalGradient {
                random_name: format!("minecraft:grad_{band}"),
                true_at_and_below: VerticalAnchor::Absolute(y),
                false_at_and_above: VerticalAnchor::Absolute(y + 1),
            },
            then_run: Box::new(MaterialRule::Condition {
                if_true: MaterialCondition::Steep,
                then_run: Box::new(MaterialRule::Block(BlockStateId((band + 1) as u32))),
            }),
        });
    }
    // Add undecided trailing conditions so every band specializes to a large tree.
    for extra in 0..40_i32 {
        children.push(MaterialRule::Condition {
            if_true: MaterialCondition::Water {
                offset: extra,
                surface_depth_multiplier: 0,
                add_stone_depth: false,
            },
            then_run: Box::new(MaterialRule::Block(BlockStateId((100 + extra) as u32))),
        });
    }
    let rule = MaterialRule::Sequence(children);

    let mut shared = None;
    let mut w_shared = MaterialConditions::<LegacyRandom, _>::new(
        generation,
        root,
        BitsetSurface {
            possible_ids: vec![0b1],
            biome_name: "minecraft:plains",
            biome_id: 0,
        },
    );
    let (mut v_shared, slot) = w_shared.prepare_shared_surface(&rule, &mut shared).unwrap();

    let mut w_plain = MaterialConditions::<LegacyRandom, _>::new(
        generation,
        root,
        BitsetSurface {
            possible_ids: vec![0b1],
            biome_name: "minecraft:plains",
            biome_id: 0,
        },
    );
    let plain_id = w_plain.add_rule(rule).unwrap();
    let mut v_plain = w_plain.surface_variants(plain_id).unwrap();

    for y in (0..160).step_by(2) {
        let got = eval_band_rule(&mut w_shared, &mut v_shared, 3, y, 5, -4);
        let want = eval_band_rule(&mut w_plain, &mut v_plain, 3, y, 5, -4);
        assert_eq!(got, want, "mismatch at y={y}");
        assert!(got.is_some(), "expected steep band hit at y={y}");
    }
    assert!(
        v_shared.retained_cost(1) > VARIANT_ENTRY_BUDGET,
        "expected test rule to exceed budget: {} <= {}",
        v_shared.retained_cost(1),
        VARIANT_ENTRY_BUDGET
    );
    w_shared.finish_shared_surface(&mut shared, v_shared, slot);
    assert!(
        shared.as_ref().unwrap().cached.is_empty(),
        "oversized variant entry must not remain cached after chunk finishes"
    );
}

struct SparseBitsetSurface {
    possible_ids: Vec<u64>,
    far_biome_id: u32,
    biome_name: &'static str,
    biome_id: u32,
}
impl MaterialSurfaceQueries for SparseBitsetSurface {
    fn possible_biome_ids(&self) -> Option<&[u64]> {
        Some(&self.possible_ids)
    }
    fn biome_index(&self, name: &str) -> Option<Option<u32>> {
        Some(match name {
            "minecraft:plains" => Some(0),
            "minecraft:desert" => Some(1),
            "minecraft:far_biome" => Some(self.far_biome_id),
            _ => None,
        })
    }
    fn biome(&mut self, _: BlockPos) -> Result<Option<Arc<str>>, MaterialRuleError> {
        Ok(Some(Arc::from(self.biome_name)))
    }
    fn biome_id(&mut self, _: BlockPos) -> Result<Option<u32>, MaterialRuleError> {
        Ok(Some(self.biome_id))
    }
    fn surface_depth(&mut self, _: i32, _: i32) -> i32 {
        0
    }
    fn surface_secondary(&mut self, _: i32, _: i32) -> f64 {
        0.0
    }
}

fn dense_mask_rule(bands: i32) -> MaterialRule {
    let mut children = Vec::with_capacity(bands as usize);
    for band in 0..bands {
        let y = band * 2;
        children.push(MaterialRule::Condition {
            if_true: MaterialCondition::VerticalGradient {
                random_name: format!("minecraft:dense_grad_{band}"),
                true_at_and_below: VerticalAnchor::Absolute(y),
                false_at_and_above: VerticalAnchor::Absolute(y + 1),
            },
            then_run: Box::new(MaterialRule::Condition {
                if_true: MaterialCondition::Biome(vec![
                    "minecraft:plains".into(),
                    "minecraft:far_biome".into(),
                ]),
                then_run: Box::new(MaterialRule::Block(BlockStateId((band + 1) as u32))),
            }),
        });
    }
    MaterialRule::Sequence(children)
}

#[test]
fn shared_surface_variants_budget_charges_dense_masks_and_cache_key() {
    let generation = WorldGenerationContext::new(0, 64, 32);
    let root = LegacyRandom::new(19).fork_positional();

    // Part 1: Few AST nodes (~99 nodes across base + all 6 bands), tiny 1-word
    // cache key, but each BiomeIds mask owns 200 u64 words (far_biome_id = 199 * 64).
    // Pass 1 visits a single band and fits in cache; Pass 2 hits cache and
    // materializes the remaining bands, cloning the dense masks past the budget.
    let dense_rule = dense_mask_rule(6);
    let far_dense_id = 199 * 64;
    let mut shared_dense = None;

    let mut w_pass1 = MaterialConditions::<LegacyRandom, _>::new(
        generation,
        root,
        SparseBitsetSurface {
            possible_ids: vec![0b11],
            far_biome_id: far_dense_id,
            biome_name: "minecraft:plains",
            biome_id: 0,
        },
    );
    let (mut v_pass1, slot_pass1) = w_pass1
        .prepare_shared_surface(&dense_rule, &mut shared_dense)
        .unwrap();
    assert!(slot_pass1.is_some());
    assert_eq!(
        eval_band_rule(&mut w_pass1, &mut v_pass1, 2, 10, 4, 0),
        Some(BlockStateId(6))
    );
    assert!(v_pass1.retained_cost(1) <= VARIANT_ENTRY_BUDGET);
    w_pass1.finish_shared_surface(&mut shared_dense, v_pass1, slot_pass1);
    assert_eq!(shared_dense.as_ref().unwrap().cached.len(), 1);

    let mut w_pass2 = MaterialConditions::<LegacyRandom, _>::new(
        generation,
        root,
        SparseBitsetSurface {
            possible_ids: vec![0b11],
            far_biome_id: far_dense_id,
            biome_name: "minecraft:plains",
            biome_id: 0,
        },
    );
    let (mut v_pass2, slot_pass2) = w_pass2
        .prepare_shared_surface(&dense_rule, &mut shared_dense)
        .unwrap();
    let mut w_plain = MaterialConditions::<LegacyRandom, _>::new(
        generation,
        root,
        SparseBitsetSurface {
            possible_ids: vec![0b11],
            far_biome_id: far_dense_id,
            biome_name: "minecraft:plains",
            biome_id: 0,
        },
    );
    let plain_id = w_plain.add_rule(dense_rule.clone()).unwrap();
    let mut v_plain = w_plain.surface_variants(plain_id).unwrap();
    for y in (0..12).step_by(2) {
        let got = eval_band_rule(&mut w_pass2, &mut v_pass2, 2, y, 4, 0);
        let want = eval_band_rule(&mut w_plain, &mut v_plain, 2, y, 4, 0);
        assert_eq!(got, want, "dense plains mismatch at y={y}");
        assert_eq!(got, Some(BlockStateId((y / 2 + 1) as u32)));
    }
    assert!(
        v_pass2.retained_cost(1) > VARIANT_ENTRY_BUDGET,
        "expected cloned dense masks to exceed budget: {} <= {}",
        v_pass2.retained_cost(1),
        VARIANT_ENTRY_BUDGET
    );
    w_pass2.finish_shared_surface(&mut shared_dense, v_pass2, slot_pass2);
    assert!(
        shared_dense.as_ref().unwrap().cached.is_empty(),
        "dense-mask variant entry must be dropped once cloned masks exceed budget"
    );

    // Non-matching biome on the same oversized dense-mask rule also matches uncached output.
    let mut w_desert = MaterialConditions::<LegacyRandom, _>::new(
        generation,
        root,
        SparseBitsetSurface {
            possible_ids: vec![0b11],
            far_biome_id: far_dense_id,
            biome_name: "minecraft:desert",
            biome_id: 1,
        },
    );
    let (mut v_desert, slot_desert) = w_desert
        .prepare_shared_surface(&dense_rule, &mut shared_dense)
        .unwrap();
    let mut w_desert_plain = MaterialConditions::<LegacyRandom, _>::new(
        generation,
        root,
        SparseBitsetSurface {
            possible_ids: vec![0b11],
            far_biome_id: far_dense_id,
            biome_name: "minecraft:desert",
            biome_id: 1,
        },
    );
    let desert_plain_id = w_desert_plain.add_rule(dense_rule.clone()).unwrap();
    let mut v_desert_plain = w_desert_plain.surface_variants(desert_plain_id).unwrap();
    for y in (0..12).step_by(2) {
        let got = eval_band_rule(&mut w_desert, &mut v_desert, 2, y, 4, 0);
        let want = eval_band_rule(&mut w_desert_plain, &mut v_desert_plain, 2, y, 4, 0);
        assert_eq!(got, want, "dense desert mismatch at y={y}");
        assert_eq!(got, None);
    }
    w_desert.finish_shared_surface(&mut shared_dense, v_desert, slot_desert);
    assert!(shared_dense.as_ref().unwrap().cached.is_empty());

    // Part 2: Calibration check — the same 6-band rule with vanilla-scale 2-word
    // masks (~65 biomes, far_biome_id = 64) and a 2-word cache key stays cached.
    let mut shared_small = None;
    let mut w_small = MaterialConditions::<LegacyRandom, _>::new(
        generation,
        root,
        SparseBitsetSurface {
            possible_ids: vec![0b11, 0b1],
            far_biome_id: 64,
            biome_name: "minecraft:plains",
            biome_id: 0,
        },
    );
    let (mut v_small, slot_small) = w_small
        .prepare_shared_surface(&dense_rule, &mut shared_small)
        .unwrap();
    let mut w_small_plain = MaterialConditions::<LegacyRandom, _>::new(
        generation,
        root,
        SparseBitsetSurface {
            possible_ids: vec![0b11, 0b1],
            far_biome_id: 64,
            biome_name: "minecraft:plains",
            biome_id: 0,
        },
    );
    let small_plain_id = w_small_plain.add_rule(dense_rule).unwrap();
    let mut v_small_plain = w_small_plain.surface_variants(small_plain_id).unwrap();
    for y in (0..12).step_by(2) {
        let got = eval_band_rule(&mut w_small, &mut v_small, 2, y, 4, 0);
        let want = eval_band_rule(&mut w_small_plain, &mut v_small_plain, 2, y, 4, 0);
        assert_eq!(got, want, "small mask mismatch at y={y}");
    }
    assert!(v_small.retained_cost(2) <= VARIANT_ENTRY_BUDGET);
    w_small.finish_shared_surface(&mut shared_small, v_small, slot_small);
    assert_eq!(
        shared_small.as_ref().unwrap().cached.len(),
        1,
        "normal 2-word biome mask entry must stay cached"
    );

    // Part 3: Oversized biome cache key (`possible_ids`) alone rejects caching even
    // for a minimal 3-node rule with a 1-word biome mask, while a normal key caches.
    let tiny_rule = MaterialRule::Condition {
        if_true: MaterialCondition::Biome(vec!["minecraft:plains".into()]),
        then_run: Box::new(MaterialRule::Block(BlockStateId(42))),
    };
    let mut oversized_key = vec![0u64; VARIANT_ENTRY_BUDGET + 1];
    oversized_key[0] = 0b11;
    oversized_key[VARIANT_ENTRY_BUDGET] = 1;
    let oversized_key_len = oversized_key.len();

    let mut shared_key = None;
    let mut w_big_key = MaterialConditions::<LegacyRandom, _>::new(
        generation,
        root,
        BitsetSurface {
            possible_ids: oversized_key.clone(),
            biome_name: "minecraft:plains",
            biome_id: 0,
        },
    );
    let (mut v_big_key, slot_big_key) = w_big_key
        .prepare_shared_surface(&tiny_rule, &mut shared_key)
        .unwrap();
    assert!(
        slot_big_key.is_none(),
        "oversized biome cache key must skip cache-slot allocation"
    );
    let mut w_big_key_plain = MaterialConditions::<LegacyRandom, _>::new(
        generation,
        root,
        BitsetSurface {
            possible_ids: oversized_key,
            biome_name: "minecraft:plains",
            biome_id: 0,
        },
    );
    let big_key_plain_id = w_big_key_plain.add_rule(tiny_rule.clone()).unwrap();
    let mut v_big_key_plain = w_big_key_plain.surface_variants(big_key_plain_id).unwrap();
    let got = eval_band_rule(&mut w_big_key, &mut v_big_key, 1, 10, 1, 0);
    let want = eval_band_rule(&mut w_big_key_plain, &mut v_big_key_plain, 1, 10, 1, 0);
    assert_eq!(got, want);
    assert_eq!(got, Some(BlockStateId(42)));
    assert!(v_big_key.retained_cost(0) <= VARIANT_ENTRY_BUDGET);
    assert!(v_big_key.retained_cost(oversized_key_len) > VARIANT_ENTRY_BUDGET);
    w_big_key.finish_shared_surface(&mut shared_key, v_big_key, slot_big_key);
    assert!(
        shared_key.as_ref().unwrap().cached.is_empty(),
        "oversized biome cache key must not be retained"
    );

    let mut w_small_key = MaterialConditions::<LegacyRandom, _>::new(
        generation,
        root,
        BitsetSurface {
            possible_ids: vec![0b11, 0b1],
            biome_name: "minecraft:plains",
            biome_id: 0,
        },
    );
    let (mut v_small_key, slot_small_key) = w_small_key
        .prepare_shared_surface(&tiny_rule, &mut shared_key)
        .unwrap();
    assert!(slot_small_key.is_some());
    assert_eq!(
        eval_band_rule(&mut w_small_key, &mut v_small_key, 1, 10, 1, 0),
        Some(BlockStateId(42))
    );
    w_small_key.finish_shared_surface(&mut shared_key, v_small_key, slot_small_key);
    assert_eq!(
        shared_key.as_ref().unwrap().cached.len(),
        1,
        "normal 2-word biome cache key must be retained"
    );
}
