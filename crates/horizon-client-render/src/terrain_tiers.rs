//! A server's terrain in two tiers by what reads it. Hot columns, the ones simulation can reach
//! (within one chunk of a block-ticking chunk, and their neighbours), keep their block words as they
//! are. Warm columns, kept only for the players' view distance, pack their sections' block words
//! (`PalettedContainer::compress_words`, LZ4) once they have stayed out of reach for
//! [`COLD_TICKS`]: what still reads them (a chunk sent to a player, a save, a command, the far
//! terrain) reads them through a small per-thread cache, and a write unpacks its section for good.
//! A column back within reach is unpacked again within [`WAKE_TICKS`].
//!
//! Light needs no tier: every section keeps it as rows (`NibbleRows`), as cheap to read as before.
//!
//! The sweep runs on the server thread between ticks' work, a few columns at a time within a time
//! budget, and on a dedicated server packs a section only where nothing else holds it ([`sole`]):
//! never a copy for a snapshot a worker holds, and never a section shared between columns (one
//! block, no words).
//!
//! In single player the server thread and its window hold the same sections (`lan/handoff.rs`),
//! which neither can change in place. There the sweep packs (or unpacks) a copy of a held section,
//! takes it for the level and publishes it in [`Swaps`]; the window puts the same copy where it
//! still holds the old section ([`Swaps::apply`]). Both hold a section's blocks, biomes and light
//! unchanged, so a swap never loses an edit: an edit on either side leaves that side with another
//! section, which the swap does not reach.
//! A cache that only remembers which section it read (a `Weak`: the chunk encoder's wire bytes and
//! heightmaps, the portal palette scan) sees a new address and reads the section again.
use crate::chunk::Section;
use crate::chunk_map::ChunkMap;
use crate::fast_hash::{FxHashMap, FxHashSet};
use crate::world::DirtySections;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

/// How long a column stays out of reach before it is packed: 10 seconds, so a player walking
/// along the edge of the simulation distance does not have columns packed and unpacked over and
/// over.
pub const COLD_TICKS: u64 = 200;
/// The longest a tick's sweep runs.
pub const BUDGET: Duration = Duration::from_micros(500);
/// The fewest ticks between the starts of two sweeps over every column: 5 seconds, as a sweep
/// visits every loaded column and a packed column reads correctly until it is unpacked.
pub const SWEEP_TICKS: u64 = 100;
/// The fewest ticks between two looks at the packed columns for ones back within reach: a second,
/// so a column a player walks towards is read packed (a decode a section) only briefly.
pub const WAKE_TICKS: u64 = 20;
/// The most sections published and not yet swapped: each is held twice until then. The sweep
/// leaves shared sections as they are while this many wait.
pub const PENDING: usize = 4096;
/// The longest a frame's swaps run.
pub const SWAP_BUDGET: Duration = Duration::from_micros(100);
/// The longest a swap waits for a column the window has still to mesh, so that its new section is
/// not decoded for that mesh at once; also how long it waits for a worker to release the column.
pub const DEFER: Duration = Duration::from_secs(5);

type Key = (i32, i32);
/// A section's column and its height in sections (block Y / 16).
type SectionKey = (i32, i32, i32);

struct Swap {
    /// The section the window holds. A `Weak` keeps its address from being reused, and makes any
    /// write through an `Arc` move the section to another one.
    from: Weak<Section>,
    /// The level's section of the same contents.
    to: Weak<Section>,
    since: Instant,
}

/// The window's counters (`horizon-ctl memory`'s `terrain_storage`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct SwapStats {
    pub published: u64,
    pub swapped: u64,
    /// Swaps of a column or section that changed or unloaded meanwhile.
    pub dropped: u64,
    pub frames: u64,
    pub busy_ns: u64,
    pub busy_max_ns: u64,
}

/// The sections a level's sweep replaced that another holder, the window, may still hold.
#[derive(Default)]
pub struct Swaps {
    pending: FxHashMap<SectionKey, Swap>,
    /// The keys of `pending`, oldest first.
    order: VecDeque<SectionKey>,
    pub stats: SwapStats,
}

enum Outcome {
    Done,
    Later,
    Gone,
}

impl Swaps {
    pub fn len(&self) -> usize {
        self.pending.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    pub fn clear(&mut self) {
        self.pending.clear();
        self.order.clear();
    }

    /// Whether a swap still to be made leads to `section`: the window holds an older one.
    fn leads_to(&self, key: SectionKey, section: &Arc<Section>) -> bool {
        self.pending
            .get(&key)
            .is_some_and(|s| std::ptr::eq(s.to.as_ptr(), Arc::as_ptr(section)))
    }

    fn publish(&mut self, key: SectionKey, from: &Arc<Section>, to: &Arc<Section>) {
        self.stats.published += 1;
        let to = Arc::downgrade(to);
        match self.pending.get_mut(&key) {
            // Replaced again before the window swapped: it still holds the first one.
            Some(swap) if std::ptr::eq(swap.to.as_ptr(), Arc::as_ptr(from)) => swap.to = to,
            Some(swap) => {
                *swap = Swap {
                    from: Arc::downgrade(from),
                    to,
                    since: Instant::now(),
                }
            }
            None => {
                let from = Arc::downgrade(from);
                let since = Instant::now();
                self.pending.insert(key, Swap { from, to, since });
                self.order.push_back(key);
            }
        }
    }

    /// The window's share of a frame: each of `worlds` that still holds a replaced section takes
    /// the new one. A column in a world's dirty sections is still to be meshed and waits
    /// ([`DEFER`]).
    pub fn apply(&mut self, worlds: &mut [(&mut ChunkMap, Option<&DirtySections>)]) {
        self.apply_within(worlds, SWAP_BUDGET, Instant::now());
    }

    fn apply_within(
        &mut self,
        worlds: &mut [(&mut ChunkMap, Option<&DirtySections>)],
        budget: Duration,
        now: Instant,
    ) {
        if self.order.is_empty() {
            return;
        }
        let started = Instant::now();
        for visited in 1..=self.order.len() {
            let Some(key) = self.order.pop_front() else {
                break;
            };
            let Some(swap) = self.pending.get(&key) else {
                continue;
            };
            let mut outcome = Outcome::Gone;
            for (chunks, dirty) in worlds.iter_mut() {
                let waited = now.saturating_duration_since(swap.since) >= DEFER;
                let meshing = !waited && dirty.is_some_and(|d| !d.column(key.0, key.1).is_empty());
                outcome = swap_in(chunks, key, swap, meshing);
                match outcome {
                    Outcome::Gone => continue,
                    Outcome::Later if waited => outcome = Outcome::Gone,
                    _ => {}
                }
                break;
            }
            match outcome {
                Outcome::Later => self.order.push_back(key),
                Outcome::Done => {
                    self.stats.swapped += 1;
                    self.pending.remove(&key);
                }
                Outcome::Gone => {
                    self.stats.dropped += 1;
                    self.pending.remove(&key);
                }
            }
            if visited.is_multiple_of(16) && started.elapsed() >= budget {
                break;
            }
        }
        let ns = started.elapsed().as_nanos() as u64;
        self.stats.frames += 1;
        self.stats.busy_ns += ns;
        self.stats.busy_max_ns = self.stats.busy_max_ns.max(ns);
    }
}

fn swap_in(chunks: &mut ChunkMap, key: SectionKey, swap: &Swap, meshing: bool) -> Outcome {
    let column = (key.0, key.1);
    let Some(chunk) = chunks.get(&column) else {
        return Outcome::Gone;
    };
    let Ok(at) = usize::try_from(key.2 - (chunk.min_y() >> 4)) else {
        return Outcome::Gone;
    };
    let holds = chunk
        .sections
        .get(at)
        .is_some_and(|s| std::ptr::eq(Arc::as_ptr(s), swap.from.as_ptr()));
    if !holds {
        return Outcome::Gone;
    }
    if meshing {
        return Outcome::Later;
    }
    let Some(to) = swap.to.upgrade() else {
        return Outcome::Gone;
    };
    chunks
        .mutate_storage(column, |chunk| match sole(chunk) {
            Some(chunk) => {
                chunk.sections[at] = to;
                Outcome::Done
            }
            // A worker reads this column: not copied for it.
            None => Outcome::Later,
        })
        .unwrap_or(Outcome::Gone)
}

/// A copy of `section` with its block words packed, or unpacked; `None` where that changes nothing.
fn repacked(section: &Section, pack: bool) -> Option<Arc<Section>> {
    let mut copy = section.clone();
    let changed = if pack {
        copy.blocks.compress_words()
    } else {
        copy.blocks.decompress_words()
    };
    changed.then(|| Arc::new(copy))
}

/// Packs, or unpacks, the block words of `section` and says whether it did. A section nothing else
/// holds changes in place (the containers keep their stamps) and moves to a fresh `Arc`, so that a
/// cache holding it by a `Weak` sees it go and reads it again. A held one is replaced by a copy
/// published in `swaps`, or left as it is without them.
fn repack(
    section: &mut Arc<Section>,
    key: SectionKey,
    pack: bool,
    swaps: Option<&Mutex<Swaps>>,
    stats: &mut TierStats,
) -> bool {
    let mut swaps = swaps.and_then(|s| s.lock().ok());
    let shared =
        Arc::strong_count(section) != 1 || swaps.as_ref().is_some_and(|s| s.leads_to(key, section));
    if !shared {
        let Some(owned) = sole(section) else {
            return false;
        };
        let changed = if pack {
            owned.blocks.compress_words()
        } else {
            owned.blocks.decompress_words()
        };
        if changed {
            let taken = std::mem::take(section);
            *section = match Arc::try_unwrap(taken) {
                Ok(owned) => Arc::new(owned),
                Err(arc) => arc,
            };
        }
        return changed;
    }
    let Some(swaps) = swaps.as_mut().filter(|s| s.len() < PENDING) else {
        stats.held += 1;
        return false;
    };
    let Some(copy) = repacked(section, pack) else {
        return false;
    };
    swaps.publish(key, section, &copy);
    *section = copy;
    true
}

/// The value of `arc` to change in place where no other `Arc` holds it. `Weak`s may: they keep
/// pointing at the same allocation, whose values a storage change does not alter. A section is
/// not changed this way: [`TerrainTiers::pack`] and [`TerrainTiers::unpack`] replace its `Arc`
/// with a fresh one, which is how the caches that remember a section by a `Weak` notice to read
/// it again.
fn sole<T: Clone>(arc: &mut Arc<T>) -> Option<&mut T> {
    (Arc::strong_count(arc) == 1).then(|| Arc::make_mut(arc))
}

/// The sweep's counters (`horizon-ctl memory`'s `terrain_storage`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct TierStats {
    pub sweeps: u64,
    pub columns_packed: u64,
    pub columns_unpacked: u64,
    pub sections_packed: u64,
    pub sections_unpacked: u64,
    /// Columns or sections left as they were because something else held them.
    pub held: u64,
    pub busy_ns: u64,
    pub busy_max_ns: u64,
}

#[derive(Default)]
pub struct TerrainTiers {
    /// Columns left to visit in this sweep.
    queue: Vec<Key>,
    /// The tick each column out of reach was first seen so.
    cold_since: FxHashMap<Key, u64>,
    /// The tick the last sweep started.
    started: Option<u64>,
    /// The columns with a packed section.
    packed: FxHashSet<Key>,
    /// The tick the packed columns were last looked at.
    woken: Option<u64>,
    pub stats: TierStats,
}

impl TerrainTiers {
    /// One tick's share of the sweep over `chunks` at tick `now`. `hot` says whether simulation can
    /// reach a column; `swaps` publishes what replaces a section a window holds too.
    pub fn tick(
        &mut self,
        now: u64,
        chunks: &mut ChunkMap,
        hot: impl Fn(i32, i32) -> bool,
        swaps: Option<&Mutex<Swaps>>,
    ) {
        self.tick_within(now, chunks, hot, swaps, BUDGET);
    }

    pub fn tick_within(
        &mut self,
        now: u64,
        chunks: &mut ChunkMap,
        hot: impl Fn(i32, i32) -> bool,
        swaps: Option<&Mutex<Swaps>>,
        budget: Duration,
    ) {
        if self
            .woken
            .is_none_or(|at| now.saturating_sub(at) >= WAKE_TICKS)
        {
            self.woken = Some(now);
            self.packed.retain(|key| chunks.contains_key(key));
            // Last in the queue, so first out.
            let back = self.packed.iter().filter(|&&(x, z)| hot(x, z));
            self.queue.extend(back);
        }
        if self.queue.is_empty() {
            if self
                .started
                .is_some_and(|at| now.saturating_sub(at) < SWEEP_TICKS)
            {
                return;
            }
            self.started = Some(now);
            self.stats.sweeps += 1;
            self.queue.extend(chunks.keys().copied());
            self.cold_since.retain(|key, _| chunks.contains_key(key));
        }
        let started = Instant::now();
        let mut visited = 0u32;
        while let Some(key) = self.queue.pop() {
            let Some(chunk) = chunks.get(&key) else {
                continue;
            };
            let packed = chunk.sections.iter().any(|s| s.blocks.is_compressed());
            if hot(key.0, key.1) {
                self.cold_since.remove(&key);
                if packed {
                    self.unpack(chunks, key, swaps);
                }
            } else {
                let since = *self.cold_since.entry(key).or_insert(now);
                let packable = chunk.lit
                    && chunk
                        .sections
                        .iter()
                        .any(|s| s.blocks.bits() != 0 && !s.blocks.is_compressed());
                if packable && now.saturating_sub(since) >= COLD_TICKS {
                    self.pack(chunks, key, swaps);
                }
            }
            visited += 1;
            if visited.is_multiple_of(4) && started.elapsed() >= budget {
                break;
            }
        }
        let ns = started.elapsed().as_nanos() as u64;
        self.stats.busy_ns += ns;
        self.stats.busy_max_ns = self.stats.busy_max_ns.max(ns);
    }

    fn pack(&mut self, chunks: &mut ChunkMap, key: Key, swaps: Option<&Mutex<Swaps>>) {
        let (stats, packed) = (&mut self.stats, &mut self.packed);
        chunks.mutate_storage(key, |column| {
            let Some(column) = sole(column) else {
                stats.held += 1;
                return;
            };
            let bottom = column.min_y() >> 4;
            let mut any = false;
            for (at, section) in (bottom..).zip(&mut column.sections) {
                if section.blocks.bits() == 0 || section.blocks.is_compressed() {
                    continue;
                }
                if repack(section, (key.0, key.1, at), true, swaps, stats) {
                    stats.sections_packed += 1;
                    any = true;
                }
            }
            if any {
                stats.columns_packed += 1;
                packed.insert(key);
            }
        });
    }

    fn unpack(&mut self, chunks: &mut ChunkMap, key: Key, swaps: Option<&Mutex<Swaps>>) {
        let (stats, packed) = (&mut self.stats, &mut self.packed);
        chunks.mutate_storage(key, |column| {
            let Some(column) = sole(column) else {
                stats.held += 1;
                return;
            };
            let bottom = column.min_y() >> 4;
            for (at, section) in (bottom..).zip(&mut column.sections) {
                if !section.blocks.is_compressed() {
                    continue;
                }
                // Held by another: the next look tries again.
                if !repack(section, (key.0, key.1, at), false, swaps, stats) {
                    return;
                }
                stats.sections_unpacked += 1;
            }
            stats.columns_unpacked += 1;
            packed.remove(&key);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::{Chunk, MIN_Y};

    /// A lit column with varied blocks in its lowest two sections.
    fn column(cx: i32, cz: i32) -> Arc<Chunk> {
        let mut chunk = Chunk::empty(cx, cz);
        for i in 0..8192 {
            let (x, y, z) = (i & 15, i >> 8, (i >> 4) & 15);
            chunk.set(x, MIN_Y + y, z, 1 + ((x * 7 + z * 3 + y) % 5) as u32);
        }
        chunk.lit = true;
        Arc::new(chunk)
    }

    fn values(chunk: &Chunk) -> Vec<u32> {
        chunk
            .sections
            .iter()
            .flat_map(|s| (0..4096).map(|i| s.get(i)))
            .collect()
    }

    #[test]
    fn cold_columns_pack_after_their_wait_and_unpack_when_hot_again() {
        let mut chunks = ChunkMap::default();
        for cx in 0..4 {
            chunks.insert((cx, 0), column(cx, 0));
        }
        let before: Vec<_> = (0..4).map(|cx| values(&chunks[&(cx, 0)])).collect();
        let stamps: Vec<_> = (0..4)
            .map(|cx| chunks[&(cx, 0)].sections[0].blocks.stamp())
            .collect();
        let packed =
            |chunks: &ChunkMap, cx: i32| chunks[&(cx, 0)].sections[0].blocks.is_compressed();
        let mut tiers = TerrainTiers::default();
        let hot_below = |limit: i32| move |x: i32, _z: i32| x < limit;
        let forever = Duration::from_secs(60);
        // Seen cold, but not for long enough yet.
        tiers.tick_within(0, &mut chunks, hot_below(2), None, forever);
        tiers.tick_within(
            COLD_TICKS - SWEEP_TICKS,
            &mut chunks,
            hot_below(2),
            None,
            forever,
        );
        assert!((0..4).all(|cx| !packed(&chunks, cx)));
        // A cache that remembers a section by a `Weak` doesn't keep it from being packed.
        let remembered = Arc::downgrade(&chunks[&(2, 0)].sections[0]);
        tiers.tick_within(COLD_TICKS, &mut chunks, hot_below(2), None, forever);
        assert!(!packed(&chunks, 0) && !packed(&chunks, 1));
        assert!(packed(&chunks, 2) && packed(&chunks, 3));
        assert!(
            remembered.upgrade().is_none(),
            "the cache sees a section to read again"
        );
        // Packed or not, every block reads the same, and the containers keep their stamps.
        for cx in 0..4 {
            assert_eq!(values(&chunks[&(cx, 0)]), before[cx as usize]);
            assert_eq!(
                chunks[&(cx, 0)].sections[0].blocks.stamp(),
                stamps[cx as usize]
            );
        }
        // A snapshot a worker holds keeps the column as it is.
        let snapshot = Arc::clone(&chunks[&(3, 0)]);
        tiers.tick_within(
            COLD_TICKS + SWEEP_TICKS,
            &mut chunks,
            hot_below(4),
            None,
            forever,
        );
        assert!(!packed(&chunks, 2));
        assert!(packed(&chunks, 3), "held by the snapshot");
        drop(snapshot);
        tiers.tick_within(
            COLD_TICKS + 2 * SWEEP_TICKS,
            &mut chunks,
            hot_below(4),
            None,
            forever,
        );
        assert!((0..4).all(|cx| !packed(&chunks, cx)));
        for cx in 0..4 {
            assert_eq!(values(&chunks[&(cx, 0)]), before[cx as usize]);
        }
    }

    #[test]
    fn a_write_to_a_packed_section_unpacks_it_and_keeps_every_other_value() {
        let mut chunks = ChunkMap::default();
        chunks.insert((0, 0), column(0, 0));
        let mut tiers = TerrainTiers::default();
        let forever = Duration::from_secs(60);
        tiers.tick_within(0, &mut chunks, |_, _| false, None, forever);
        tiers.tick_within(COLD_TICKS, &mut chunks, |_, _| false, None, forever);
        assert!(chunks[&(0, 0)].sections[0].blocks.is_compressed());
        let mut expected = values(&chunks[&(0, 0)]);
        chunks.mutate_chunk((0, 0), |c| Arc::make_mut(c).set(3, MIN_Y + 2, 5, 9));
        expected[2 << 8 | 5 << 4 | 3] = 9;
        assert!(!chunks[&(0, 0)].sections[0].blocks.is_compressed());
        assert!(chunks[&(0, 0)].sections[1].blocks.is_compressed());
        assert_eq!(values(&chunks[&(0, 0)]), expected);
    }

    /// A level's sweep and a window holding the same sections of its one column.
    struct Shared {
        level: ChunkMap,
        window: ChunkMap,
        tiers: TerrainTiers,
        swaps: Mutex<Swaps>,
    }

    impl Shared {
        fn new() -> Self {
            let mine = column(0, 0);
            let mut level = ChunkMap::default();
            let mut window = ChunkMap::default();
            window.insert((0, 0), Arc::new((*mine).clone()));
            level.insert((0, 0), mine);
            Self {
                level,
                window,
                tiers: TerrainTiers::default(),
                swaps: Mutex::default(),
            }
        }

        fn sweep(&mut self, now: u64, hot: bool) {
            self.tiers.tick_within(
                now,
                &mut self.level,
                |_, _| hot,
                Some(&self.swaps),
                Duration::from_secs(60),
            );
        }

        fn swap(&mut self, dirty: Option<&DirtySections>, after: Duration) {
            self.swaps.lock().unwrap().apply_within(
                &mut [(&mut self.window, dirty)],
                Duration::from_secs(60),
                Instant::now() + after,
            );
        }

        fn packed(&mut self) {
            self.sweep(0, false);
            self.sweep(COLD_TICKS, false);
        }

        fn same(&self, at: usize) -> bool {
            Arc::ptr_eq(
                &self.level[&(0, 0)].sections[at],
                &self.window[&(0, 0)].sections[at],
            )
        }

        fn pending(&self) -> usize {
            self.swaps.lock().unwrap().len()
        }
    }

    #[test]
    fn a_shared_section_is_packed_once_for_both_holders() {
        let mut shared = Shared::new();
        let before = values(&shared.window[&(0, 0)]);
        shared.packed();
        assert!(shared.level[&(0, 0)].sections[0].blocks.is_compressed());
        assert_eq!(shared.pending(), 2);
        shared.swap(None, Duration::ZERO);
        assert!(shared.same(0) && shared.same(1));
        assert_eq!(shared.pending(), 0);
        assert_eq!(values(&shared.level[&(0, 0)]), before);
        assert_eq!(values(&shared.window[&(0, 0)]), before);
    }

    #[test]
    fn an_edit_on_either_side_before_the_swap_survives_it() {
        let mut shared = Shared::new();
        let before = values(&shared.window[&(0, 0)]);
        shared.packed();
        let edit = |chunks: &mut ChunkMap, y: i32, state| {
            chunks.mutate_chunk((0, 0), |c| Arc::make_mut(c).set(3, MIN_Y + y, 5, state));
        };
        // The window edits its first section, the level its second.
        edit(&mut shared.window, 2, 9);
        edit(&mut shared.level, 18, 11);
        shared.swap(None, Duration::ZERO);
        let mut window = before.clone();
        window[2 << 8 | 5 << 4 | 3] = 9;
        assert_eq!(values(&shared.window[&(0, 0)]), window);
        let mut level = before;
        level[18 << 8 | 5 << 4 | 3] = 11;
        assert_eq!(values(&shared.level[&(0, 0)]), level);
        assert_eq!(shared.pending(), 0);
    }

    #[test]
    fn a_column_back_in_reach_is_unpacked_once_for_both_holders() {
        let mut shared = Shared::new();
        let before = values(&shared.window[&(0, 0)]);
        shared.packed();
        shared.swap(None, Duration::ZERO);
        shared.sweep(COLD_TICKS + WAKE_TICKS, true);
        shared.swap(None, Duration::ZERO);
        assert!(shared.same(0) && shared.same(1));
        assert!(!shared.window[&(0, 0)].sections[0].blocks.is_compressed());
        assert_eq!(values(&shared.window[&(0, 0)]), before);
    }

    #[test]
    fn a_window_that_missed_the_packing_gets_the_unpacked_section() {
        let mut shared = Shared::new();
        shared.packed();
        shared.sweep(COLD_TICKS + WAKE_TICKS, true);
        shared.swap(None, Duration::ZERO);
        assert!(shared.same(0) && shared.same(1));
        assert!(!shared.window[&(0, 0)].sections[0].blocks.is_compressed());
    }

    #[test]
    fn a_column_still_to_be_meshed_swaps_later() {
        let mut shared = Shared::new();
        shared.packed();
        let mut dirty = DirtySections::default();
        dirty.insert((0, 3, 0));
        shared.swap(Some(&dirty), Duration::ZERO);
        assert!(!shared.same(0));
        assert_eq!(shared.pending(), 2);
        shared.swap(Some(&dirty), DEFER);
        assert!(shared.same(0));
    }

    #[test]
    fn a_swap_for_an_unloaded_column_is_dropped() {
        let mut shared = Shared::new();
        shared.packed();
        shared.window.remove(&(0, 0));
        shared.swap(None, Duration::ZERO);
        assert_eq!(shared.pending(), 0);
        assert!(shared.window.get(&(0, 0)).is_none());
    }
}
