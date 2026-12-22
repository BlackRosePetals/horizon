//! Vanilla's A* pathfinder (`PathFinder`, `BinaryHeap`, `Node`, `Path`) with
//! the walking, swimming, flying and amphibious node evaluators
//! (`WalkNodeEvaluator`, `SwimNodeEvaluator`, `FlyNodeEvaluator`,
//! `AmphibiousNodeEvaluator`), ported rule for rule.
use super::{
    MobWorld,
    data::{self, PathComputationType, ResolvedState},
};
use crate::blocks::Fluid;
use crate::chunk::Chunk;
use crate::fast_hash::FxHashMap;
use horizon_core::geometry::{Aabb, Vec3};
use horizon_core::position::BlockPos;
use horizon_core::random::{EntityRandom, RandomSource};
use horizon_world::registry::BlockStateId;
use smallvec::SmallVec;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};

/// The node kinds, moved to `mod_api` so mods can name them (arismoko/horizon#944).
pub use mod_api::PathType;
pub const PATH_TYPES: usize = PathType::COUNT;
const _: () = assert!(PathType::COUNT <= u32::BITS as usize);

/// Borrowed for one search (or one standalone neighbour scan). A new tag map
/// or state table always starts with fresh membership answers.
enum FireTag<'a> {
    /// Exact vanilla tag: `{"minecraft:fire", "minecraft:soul_fire"}`.
    Vanilla,
    /// Tag is absent or empty.
    Empty,
    /// A few states (e.g. air and the floor) recur across most of the 24
    /// neighbour reads. Cache both hits and misses without a registry-sized table.
    Custom {
        names: &'a HashSet<String>,
        slots: [Cell<u64>; 8],
    },
}
impl<'a> FireTag<'a> {
    #[inline]
    fn of(block_tags: &'a HashMap<String, HashSet<String>>) -> Self {
        match block_tags.get("minecraft:fire") {
            None => Self::Empty,
            Some(set) if set.is_empty() => Self::Empty,
            Some(set)
                if set.len() == 2
                    && set.contains("minecraft:fire")
                    && set.contains("minecraft:soul_fire") =>
            {
                Self::Vanilla
            }
            Some(names) => Self::Custom {
                names,
                slots: [const { Cell::new(u64::MAX) }; 8],
            },
        }
    }

    #[inline]
    fn contains(&self, w: &MobWorld<'_>, state: BlockStateId, flags: u8) -> bool {
        match self {
            Self::Vanilla => flags & data::ADJ_VANILLA_FIRE != 0,
            Self::Empty => false,
            Self::Custom { names, slots } => {
                // Full u32 id above the membership bit. Even u32::MAX cannot
                // match an empty slot; a collision just replaces the old entry.
                let slot = &slots[state.0 as usize % slots.len()];
                let entry = slot.get();
                let id = u64::from(state.0);
                if entry >> 1 == id {
                    return entry & 1 != 0;
                }
                let member = names.contains(&*w.facts.get(state).name);
                slot.set((id << 1) | u64::from(member));
                member
            }
        }
    }
}

/// Fixed-capacity stack buffer for evaluated node neighbours (at most 26 across
/// walk, amphibious, swim and fly evaluators, matching vanilla's `Node[32]`).
struct Neighbors {
    buf: [u32; 32],
    len: usize,
}
impl Neighbors {
    #[inline]
    fn new() -> Self {
        Self {
            buf: [0; 32],
            len: 0,
        }
    }
    #[inline]
    fn clear(&mut self) {
        self.len = 0;
    }
    #[inline]
    fn push(&mut self, node: u32) {
        debug_assert!(self.len < self.buf.len());
        if let Some(slot) = self.buf.get_mut(self.len) {
            *slot = node;
            self.len += 1;
        }
    }
    #[inline]
    fn as_slice(&self) -> &[u32] {
        &self.buf[..self.len]
    }
}

/// Last-visited chunk entry cached inside [`Finder`] to avoid repeated
/// `ChunkMap` lookups across a node's 24 neighbour reads.
#[derive(Clone, Copy)]
struct CachedChunk<'w> {
    key: (i32, i32),
    chunk: Option<&'w Chunk>,
}

impl MobWorld<'_> {
    #[inline]
    fn classify_state_resolved(
        &self,
        state: BlockStateId,
        pos: [i32; 3],
        resolved: &[ResolvedState],
    ) -> PathType {
        self.mob_hooks
            .and_then(|hooks| hooks.block_path_type(state, pos))
            .unwrap_or_else(|| {
                resolved
                    .get(state.0 as usize)
                    .map_or_else(|| self.data.path_type(state), ResolvedState::path_type)
            })
    }
    #[inline]
    fn path_type_from_loaded_state(
        &self,
        pos: [i32; 3],
        state: BlockStateId,
        resolved: &[ResolvedState],
    ) -> PathType {
        if self.mob_hooks.is_none() {
            return resolved
                .get(state.0 as usize)
                .map_or_else(|| self.data.path_type(state), ResolvedState::path_type);
        }
        self.world
            .cached_path_type(BlockPos::new(pos[0], pos[1], pos[2]), || {
                self.classify_state_resolved(state, pos, resolved)
            })
    }
    #[inline]
    pub fn path_type_from_state(&self, x: i32, y: i32, z: i32) -> PathType {
        if self.mob_hooks.is_none() {
            return self.data.path_type(self.world.block(x, y, z));
        }
        self.world.cached_path_type(BlockPos::new(x, y, z), || {
            let state = self.world.block(x, y, z);
            self.mob_hooks
                .and_then(|hooks| hooks.block_path_type(state, [x, y, z]))
                .unwrap_or_else(|| self.data.path_type(state))
        })
    }
    /// WalkNodeEvaluator.getPathTypeStatic.
    /// A mod's supplied path is classified through here, so every block step
    /// saturates: a finite coordinate at `i32::MIN` or `i32::MAX` is never
    /// refused, and never overflows a checked build either (arismoko/horizon#4443).
    ///
    /// Keep raw lookups in vanilla order, including after silent writes
    /// followed by eviction. Only the final neighbour scan is memoized.
    pub fn path_type_static(&self, x: i32, y: i32, z: i32) -> PathType {
        self.path_type_static_given(x, y, z, None)
    }
    /// [`Self::path_type_static`] for a cell whose state the caller already
    /// fetched (and has not let change since): the classification compute
    /// reads that state instead of looking the cell up again. The cache key,
    /// the hooks asked and the neighbour scan are the same.
    pub fn path_type_static_with_state(
        &self,
        x: i32,
        y: i32,
        z: i32,
        state: BlockStateId,
    ) -> PathType {
        self.path_type_static_given(x, y, z, Some(state))
    }
    fn path_type_static_given(
        &self,
        x: i32,
        y: i32,
        z: i32,
        given: Option<BlockStateId>,
    ) -> PathType {
        let t = match given {
            Some(state) if self.mob_hooks.is_none() => self.data.path_type(state),
            Some(state) => self.world.cached_path_type(BlockPos::new(x, y, z), || {
                self.mob_hooks
                    .and_then(|hooks| hooks.block_path_type(state, [x, y, z]))
                    .unwrap_or_else(|| self.data.path_type(state))
            }),
            None => self.path_type_from_state(x, y, z),
        };
        if t == PathType::Open && y > self.world.bottom_y() {
            match self.path_type_from_state(x, y.saturating_sub(1), z) {
                PathType::Open | PathType::Water | PathType::Lava | PathType::Walkable => {
                    PathType::Open
                }
                PathType::Fire => PathType::Fire,
                PathType::Damaging => PathType::Damaging,
                PathType::StickyHoney => PathType::StickyHoney,
                PathType::PowderSnow => PathType::OnTopOfPowderSnow,
                PathType::DamageCautious => PathType::DamageCautious,
                PathType::Trapdoor => PathType::OnTopOfTrapdoor,
                _ if self.caches_walk_path_type(&FireTag::of(self.block_tags)) => self
                    .world
                    .cached_static_path_type(BlockPos::new(x, y, z), || {
                        self.check_neighbours(x, y, z, PathType::Walkable)
                    }),
                _ => self.check_neighbours(x, y, z, PathType::Walkable),
            }
        } else {
            t
        }
    }
    /// Whether the static walk type depends only on blocks (no positional
    /// path-type hooks and the exact vanilla `#minecraft:fire` tag).
    fn caches_walk_path_type(&self, fire_tag: &FireTag<'_>) -> bool {
        matches!(fire_tag, FireTag::Vanilla)
            && !self
                .mob_hooks
                .is_some_and(|hooks| hooks.positional_path_type_hooks())
    }
    /// WalkNodeEvaluator.checkNeighbourBlocks: the first neighbour that gives a node a type
    /// (`getAdjacentBlockPathType`) decides it. The neighbour step saturates, so a
    /// node at the edge of the `i32` range still reads its eight neighbours (arismoko/horizon#4443).
    pub fn check_neighbours(&self, x: i32, y: i32, z: i32, t: PathType) -> PathType {
        let resolved = self.data.resolved_states(self.facts);
        let fire_tag = FireTag::of(self.block_tags);
        self.check_neighbours_with([x, y, z], t, resolved, &fire_tag, |bx, by, bz| {
            self.world.block(bx, by, bz)
        })
    }
    #[inline]
    fn check_neighbours_with(
        &self,
        origin: [i32; 3],
        t: PathType,
        resolved: &[ResolvedState],
        fire_tag: &FireTag<'_>,
        mut block_at: impl FnMut(i32, i32, i32) -> BlockStateId,
    ) -> PathType {
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if dx == 0 && dz == 0 {
                        continue;
                    }
                    let pos = [
                        origin[0].saturating_add(dx),
                        origin[1].saturating_add(dy),
                        origin[2].saturating_add(dz),
                    ];
                    let state = block_at(pos[0], pos[1], pos[2]);
                    let flags = resolved.get(state.0 as usize).map_or_else(
                        || data::adjacent_flags_for_facts(self.facts.get(state)),
                        ResolvedState::adjacent_flags,
                    );
                    let default = if flags == 0 && !matches!(fire_tag, FireTag::Custom { .. }) {
                        None
                    } else if flags & data::ADJ_SWEET_BERRY_BUSH != 0 {
                        Some(PathType::DamagingInNeighbor)
                    } else if flags & data::ADJ_ALWAYS_BURNING != 0
                        || fire_tag.contains(self, state, flags)
                    {
                        Some(PathType::FireInNeighbor)
                    } else {
                        None
                    };
                    let own = if let Some(hooks) = self.mob_hooks {
                        let own = self.path_type_from_loaded_state(pos, state, resolved);
                        if let Some(adjacent) =
                            hooks.adjacent_block_path_type(state, pos, own, default)
                        {
                            return adjacent;
                        }
                        own
                    } else {
                        if let Some(adjacent) = default {
                            return adjacent;
                        }
                        // No hooks: the type is the state's own, which the world's
                        // per-position cache only holds because it computed it from the same
                        // state (and drops it when the block changes).
                        self.classify_state_resolved(state, pos, resolved)
                    };
                    // A declined block answer keeps this neighbour's fluid
                    // contribution before the vanilla type mappings.
                    if flags & data::ADJ_WATER_FLUID != 0 && self.fluid_water_border(state, own) {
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
    /// Whether a neighbour's fluid alone makes a water border. Vanilla uses the
    /// neighbour's path type, not raw water: waterlogged solids with a non-Water
    /// type do not make a border. Keep the fluid fallback for modded fluids and
    /// for water whose normally Water classification a positional hook replaced.
    fn fluid_water_border(&self, state: BlockStateId, own: PathType) -> bool {
        match self.facts.get(state).fluid {
            Fluid::Modded => true,
            Fluid::Water => own != PathType::Water && self.data.path_type(state) == PathType::Water,
            _ => false,
        }
    }
    /// WalkNodeEvaluator.getFloorLevel(level, pos). Saturating, as the
    /// neighbour step is: a follower asking under a node at `i32::MIN` lands on
    /// the same block instead of overflowing (arismoko/horizon#4443).
    pub fn floor_level(&self, x: i32, y: i32, z: i32) -> f64 {
        let below = y.saturating_sub(1);
        f64::from(below) + f64::from(self.data.state(self.world.block(x, below, z)).top)
    }
}

/// The parts of a mob the node evaluators read (`Mob` accessors at prepare time).
#[derive(Clone, Debug)]
pub struct PathMob {
    pub position: Vec3,
    pub width: f32,
    pub height: f32,
    pub on_ground: bool,
    pub in_water: bool,
    pub max_up_step: f32,
    pub max_fall_distance: i32,
    pub malus: [Option<f32>; PATH_TYPES],
    pub can_float: bool,
    pub can_open_doors: bool,
    pub can_pass_doors: bool,
    pub can_walk_over_fences: bool,
    /// Striders stand on lava (`canStandOnFluid`).
    pub stands_on_lava: bool,
    /// A heart-bound creaking's heart (`Creaking.getHomePos`): its
    /// `HomeNodeEvaluator` keeps paths within 32 blocks of it.
    pub home: Option<[i32; 3]>,
}
impl PathMob {
    pub fn malus(&self, t: PathType) -> f32 {
        self.malus[t as usize].unwrap_or_else(|| t.malus())
    }
    pub fn bounds(&self) -> Aabb {
        let w = f64::from(self.width) / 2.0;
        Aabb::new(
            Vec3::new(self.position.x - w, self.position.y, self.position.z - w),
            Vec3::new(
                self.position.x + w,
                self.position.y + f64::from(self.height),
                self.position.z + w,
            ),
        )
    }
    fn block_position(&self) -> [i32; 3] {
        [
            self.position.x.floor() as i32,
            self.position.y.floor() as i32,
            self.position.z.floor() as i32,
        ]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Evaluator {
    Walk,
    Swim { breach: bool },
    Fly,
    Amphibious { prefers_shallow: bool },
}

#[derive(Clone, Debug)]
pub struct Node {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    heap: i32,
    g: f32,
    h: f32,
    f: f32,
    came_from: Option<u32>,
    pub closed: bool,
    walked: f32,
    pub cost_malus: f32,
    pub kind: PathType,
}
impl Node {
    fn new(x: i32, y: i32, z: i32) -> Self {
        Self {
            x,
            y,
            z,
            heap: -1,
            g: 0.0,
            h: 0.0,
            f: 0.0,
            came_from: None,
            closed: false,
            walked: 0.0,
            cost_malus: 0.0,
            kind: PathType::Blocked,
        }
    }
    fn distance(&self, x: i32, y: i32, z: i32) -> f32 {
        let (dx, dy, dz) = (
            (x - self.x) as f32,
            (y - self.y) as f32,
            (z - self.z) as f32,
        );
        (dx * dx + dy * dy + dz * dz).sqrt()
    }
    /// `Node.distanceToXZ`: the distance with the height left out.
    fn distance_xz(&self, x: i32, z: i32) -> f32 {
        let (dx, dz) = ((x - self.x) as f32, (z - self.z) as f32);
        (dx * dx + dz * dz).sqrt()
    }
    fn manhattan(&self, x: i32, y: i32, z: i32) -> f32 {
        ((x - self.x).abs() + (y - self.y).abs() + (z - self.z).abs()) as f32
    }
}

/// A computed path: node positions, the requested target and whether it was reached.
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    pub nodes: Vec<PathNode>,
    pub next: usize,
    pub target: [i32; 3],
    pub dist_to_target: f32,
    pub reached: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathNode {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub kind: PathType,
}
impl Path {
    fn new(nodes: Vec<PathNode>, target: [i32; 3], reached: bool) -> Self {
        let dist_to_target = nodes.last().map_or(f32::MAX, |n| {
            ((n.x - target[0]).abs() + (n.y - target[1]).abs() + (n.z - target[2]).abs()) as f32
        });
        Self {
            nodes,
            next: 0,
            target,
            dist_to_target,
            reached,
        }
    }
    pub fn is_done(&self) -> bool {
        self.next >= self.nodes.len()
    }
    pub fn advance(&mut self) {
        self.next += 1;
    }
    pub fn end(&self) -> Option<PathNode> {
        self.nodes.last().copied()
    }
    pub fn next_node(&self) -> PathNode {
        self.nodes[self.next]
    }
    /// Path.getEntityPosAtNode: node corner plus half the mob's block width.
    pub fn entity_pos_at(&self, index: usize, width: f32) -> Vec3 {
        let n = self.nodes[index];
        let half = f64::from((width + 1.0) as i32) * 0.5;
        Vec3::new(f64::from(n.x) + half, f64::from(n.y), f64::from(n.z) + half)
    }
    pub fn same_as(&self, other: Option<&Path>) -> bool {
        other.is_some_and(|o| o.nodes == self.nodes)
    }
    /// `PathNavigation.trimPath`: a node standing on a cauldron
    /// (`BlockTags.CAULDRONS`) is raised onto its rim, and the node after it is
    /// raised to the rim's height too when it is not above the cauldron, so a
    /// route that ends on a cauldron (a leatherworker's job site) aims at the
    /// top face instead of into the block.
    pub fn raise_cauldron_nodes(&mut self, mut is_cauldron: impl FnMut(i32, i32, i32) -> bool) {
        for i in 0..self.nodes.len() {
            let node = self.nodes[i];
            if !is_cauldron(node.x, node.y, node.z) {
                continue;
            }
            self.nodes[i].y = node.y.saturating_add(1);
            if let Some(&next) = self.nodes.get(i + 1)
                && node.y >= next.y
            {
                self.nodes[i + 1] = PathNode {
                    y: node.y.saturating_add(1),
                    ..next
                };
            }
        }
    }
}

struct Target {
    x: i32,
    y: i32,
    z: i32,
    best_h: f32,
    best: Option<u32>,
    reached: bool,
    pos: [i32; 3],
}

#[path = "path_heap.rs"]
mod path_heap;
pub use path_heap::{BinaryHeap, HeapNode};

impl HeapNode for Node {
    fn heap_idx(&self) -> i32 {
        self.heap
    }
    fn set_heap_idx(&mut self, idx: i32) {
        self.heap = idx;
    }
    fn f_cost(&self) -> f32 {
        self.f
    }
    fn set_f_cost(&mut self, cost: f32) {
        self.f = cost;
    }
}

/// Reusable allocation buffers for pathfinding queries.
#[derive(Default)]
pub struct FinderBuffers {
    pub nodes: Vec<Node>,
    pub index: FxHashMap<(i32, i32, i32), u32>,
    pub heap: BinaryHeap,
    pub types: FxHashMap<(i32, i32, i32), PathType>,
    pub statics: std::cell::RefCell<FxHashMap<(i32, i32, i32), PathType>>,
    pub collisions: FxHashMap<[u64; 6], bool>,
}

impl FinderBuffers {
    pub fn new() -> Self {
        Self {
            nodes: Vec::with_capacity(256),
            index: FxHashMap::default(),
            heap: BinaryHeap::with_capacity(256),
            types: FxHashMap::default(),
            statics: std::cell::RefCell::new(FxHashMap::default()),
            collisions: FxHashMap::default(),
        }
    }

    pub fn clear(&mut self) {
        self.nodes.clear();
        self.index.clear();
        self.heap.clear();
        self.types.clear();
        self.statics.borrow_mut().clear();
        self.collisions.clear();
    }
}

thread_local! {
    static TLS_BUFFERS: std::cell::RefCell<FinderBuffers> = std::cell::RefCell::new(FinderBuffers::new());
}

/// One pathfinding query: the node arena, open set and per-query caches.
pub struct Finder<'a, 'w> {
    w: &'a MobWorld<'w>,
    mob: &'a PathMob,
    eval: Evaluator,
    nodes: Vec<Node>,
    index: FxHashMap<(i32, i32, i32), u32>,
    heap: BinaryHeap,
    types: FxHashMap<(i32, i32, i32), PathType>,
    /// `path_type` of each position asked during this query: it reads up to
    /// 26 blocks, and overlapping mob boxes ask for the same positions.
    statics: std::cell::RefCell<FxHashMap<(i32, i32, i32), PathType>>,
    collisions: FxHashMap<[u64; 6], bool>,
    entity_width: i32,
    entity_height: i32,
    entity_depth: i32,
    resolved: &'w [ResolvedState],
    fire_tag: FireTag<'w>,
    last_chunk: Cell<Option<CachedChunk<'w>>>,
    /// The last section `check_neighbours` asked about: its chunk, its number, and whether none of
    /// its block states can give a neighbour a type.
    inert_section: Cell<Option<((i32, i32), usize, bool)>>,
    mob_on_rail: Cell<Option<bool>>,
    /// `PathFinder.distance` costs a step by its horizontal distance only:
    /// the warden's path finder (`Warden.createNavigation`).
    horizontal_step_cost: bool,
    /// The mob's own random (`Mob.getRandom`), for the small flyer's start
    /// candidates. `None` for a finder that only classifies positions.
    random: Option<&'a mut EntityRandom>,
}

impl<'a, 'w> Drop for Finder<'a, 'w> {
    fn drop(&mut self) {
        TLS_BUFFERS.with(|cell| {
            if let Ok(mut buf) = cell.try_borrow_mut() {
                self.nodes.clear();
                self.index.clear();
                self.heap.clear();
                self.types.clear();
                self.statics.borrow_mut().clear();
                self.collisions.clear();
                buf.nodes = std::mem::take(&mut self.nodes);
                buf.index = std::mem::take(&mut self.index);
                buf.heap = std::mem::take(&mut self.heap);
                buf.types = std::mem::take(&mut self.types);
                buf.statics = std::mem::take(&mut self.statics);
                buf.collisions = std::mem::take(&mut self.collisions);
            }
        });
    }
}

/// Classify one swim cell without reading the block below when it already
/// contains water. The below-block lookup is only needed for a breach.
#[inline]
fn swim_cell_type(
    fluid: Fluid,
    below_water: impl FnOnce() -> bool,
    is_air: impl FnOnce() -> bool,
) -> Option<PathType> {
    if fluid == Fluid::Water {
        return None;
    }
    if fluid == Fluid::None && below_water() && is_air() {
        Some(PathType::Breach)
    } else {
        Some(PathType::Blocked)
    }
}

/// Reduce a bounding-box `PathType` bitmask into `WalkNodeEvaluator.getPathTypeOfMob`,
/// visiting set bits in `EnumSet` declaration order (ascending bit index).
#[inline]
fn resolve_bb_mask(
    mask: u32,
    current: impl FnOnce() -> PathType,
    entity_width: i32,
    malus: impl Fn(PathType) -> f32,
) -> PathType {
    const FENCE_BIT: u32 = 1u32 << (PathType::Fence as u8);
    const UNPASSABLE_RAIL_BIT: u32 = 1u32 << (PathType::UnpassableRail as u8);
    if mask.count_ones() == 1 {
        return PathType::ALL[mask.trailing_zeros() as usize];
    }
    if mask & FENCE_BIT != 0 {
        return PathType::Fence;
    }
    if mask & UNPASSABLE_RAIL_BIT != 0 {
        return PathType::UnpassableRail;
    }
    let mut highest = PathType::Blocked;
    let mut highest_malus = malus(highest);
    let mut rem = mask;
    while rem != 0 {
        let bit = rem.trailing_zeros() as usize;
        rem &= rem - 1;
        let t = PathType::ALL[bit];
        let m = malus(t);
        if m < 0.0 {
            return t;
        }
        if m >= highest_malus {
            highest_malus = m;
            highest = t;
        }
    }
    let current = current();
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

impl<'a, 'w> Finder<'a, 'w> {
    pub fn new(w: &'a MobWorld<'w>, mob: &'a PathMob, eval: Evaluator) -> Self {
        let (nodes, index, heap, types, statics, collisions) = TLS_BUFFERS.with(|cell| {
            if let Ok(mut buf) = cell.try_borrow_mut() {
                buf.clear();
                (
                    std::mem::take(&mut buf.nodes),
                    std::mem::take(&mut buf.index),
                    std::mem::take(&mut buf.heap),
                    std::mem::take(&mut buf.types),
                    std::mem::take(&mut buf.statics),
                    std::mem::take(&mut buf.collisions),
                )
            } else {
                (
                    Vec::with_capacity(128),
                    FxHashMap::default(),
                    BinaryHeap::with_capacity(128),
                    FxHashMap::default(),
                    std::cell::RefCell::new(FxHashMap::default()),
                    FxHashMap::default(),
                )
            }
        });
        Self {
            w,
            mob,
            eval,
            nodes,
            index,
            heap,
            types,
            statics,
            collisions,
            entity_width: (mob.width + 1.0).floor() as i32,
            entity_height: (mob.height + 1.0).floor() as i32,
            entity_depth: (mob.width + 1.0).floor() as i32,
            resolved: w.data.resolved_states(w.facts),
            fire_tag: FireTag::of(w.block_tags),
            last_chunk: Cell::new(None),
            inert_section: Cell::new(None),
            mob_on_rail: Cell::new(None),
            horizontal_step_cost: false,
            random: None,
        }
    }
    /// `Warden.createNavigation`'s `PathFinder`, whose `distance` is
    /// `Node.distanceToXZ`: a step's walked distance and `g` cost leave its
    /// height out. The heuristic and the start cut-off stay 3D.
    pub fn horizontal_step_cost(mut self, on: bool) -> Self {
        self.horizontal_step_cost = on;
        self
    }
    /// Give the search the mob's own random, which vanilla's flying start
    /// draws from (`FlyNodeEvaluator.iteratePathfindingStartNodeCandidatePositions`).
    /// Without it a small flyer's start falls back to its box's corners.
    pub fn with_random(mut self, random: &'a mut EntityRandom) -> Self {
        self.random = Some(random);
        self
    }
    /// Mob.getPathfindingMalus; AmphibiousNodeEvaluator.prepare overrides three
    /// maluses for the duration of the query.
    fn malus(&self, t: PathType) -> f32 {
        if let Evaluator::Amphibious { .. } = self.eval {
            match t {
                PathType::Water => return 0.0,
                PathType::Walkable => return 6.0,
                PathType::WaterBorder => return 4.0,
                _ => {}
            }
        }
        self.mob.malus(t)
    }
    /// The static `PathType` of a position under this finder's evaluator,
    /// through the world's cached classification. One classification per
    /// position: a mod's supplied path is classified here on submit.
    pub fn path_type_at(&self, x: i32, y: i32, z: i32) -> PathType {
        self.path_type(x, y, z)
    }
    // --- world access -------------------------------------------------
    #[inline(always)]
    fn chunk_at(&self, x: i32, z: i32) -> Option<&'w Chunk> {
        let key = (x >> 4, z >> 4);
        match self.last_chunk.get() {
            Some(cached) if cached.key == key => cached.chunk,
            _ => {
                let fetched = self.w.world.chunks.get_chunk(key.0, key.1);
                self.last_chunk.set(Some(CachedChunk {
                    key,
                    chunk: fetched,
                }));
                fetched
            }
        }
    }
    #[inline(always)]
    fn block(&self, x: i32, y: i32, z: i32) -> BlockStateId {
        match self.chunk_at(x, z) {
            Some(chunk) => chunk.block(x & 15, y, z & 15),
            None => self.w.world.air,
        }
    }
    fn state(&self, x: i32, y: i32, z: i32) -> data::StateData {
        self.w.data.state(self.block(x, y, z))
    }
    fn pathfindable(&self, x: i32, y: i32, z: i32, kind: PathComputationType) -> bool {
        self.w
            .data
            .pathfindable_in(self.resolved, self.block(x, y, z), kind)
    }
    fn type_from_state(&self, x: i32, y: i32, z: i32) -> PathType {
        self.w.world.cached_path_type(BlockPos::new(x, y, z), || {
            let state = self.block(x, y, z);
            self.w
                .classify_state_resolved(state, [x, y, z], self.resolved)
        })
    }
    fn fluid(&self, x: i32, y: i32, z: i32) -> Fluid {
        self.w.facts.get(self.block(x, y, z)).fluid
    }
    fn is_air(&self, x: i32, y: i32, z: i32) -> bool {
        self.w.facts.is_air(self.block(x, y, z))
    }
    /// WalkNodeEvaluator.getFloorLevel(level, pos).
    pub fn static_floor(&self, x: i32, y: i32, z: i32) -> f64 {
        let below = y.saturating_sub(1);
        f64::from(below) + f64::from(self.state(x, below, z).top)
    }
    fn floor_level(&self, x: i32, y: i32, z: i32) -> f64 {
        let amphibious = matches!(self.eval, Evaluator::Amphibious { .. });
        if (self.mob.can_float || amphibious) && self.fluid(x, y, z) == Fluid::Water {
            f64::from(y) + 0.5
        } else {
            self.static_floor(x, y, z)
        }
    }
    fn has_collisions(&mut self, b: Aabb) -> bool {
        let (lo, hi) = (b.min_position(), b.max_position());
        let key = [
            lo.x.to_bits(),
            lo.y.to_bits(),
            lo.z.to_bits(),
            hi.x.to_bits(),
            hi.y.to_bits(),
            hi.z.to_bits(),
        ];
        if let Some(v) = self.collisions.get(&key) {
            return *v;
        }
        let v = !self.w.no_collision(b);
        self.collisions.insert(key, v);
        v
    }
    // --- path types -----------------------------------------------------
    /// WalkNodeEvaluator.getPathTypeStatic (+ the fly/amphibious overrides).
    /// The world doesn't change during a query, so each position's type is
    /// worked out once.
    fn path_type(&self, x: i32, y: i32, z: i32) -> PathType {
        if let Some(t) = self.statics.borrow().get(&(x, y, z)) {
            return *t;
        }
        let t = self.compute_path_type(x, y, z);
        self.statics.borrow_mut().insert((x, y, z), t);
        t
    }
    fn compute_path_type(&self, x: i32, y: i32, z: i32) -> PathType {
        if self.beyond_home(x, y, z) {
            return PathType::Blocked;
        }
        match self.eval {
            Evaluator::Fly => self.fly_path_type(x, y, z),
            Evaluator::Amphibious { .. } => {
                let t = self.type_from_state(x, y, z);
                if t == PathType::Water {
                    for (dx, dy, dz) in [
                        (0, -1, 0),
                        (0, 1, 0),
                        (0, 0, -1),
                        (0, 0, 1),
                        (-1, 0, 0),
                        (1, 0, 0),
                    ] {
                        if self.type_from_state(
                            x.saturating_add(dx),
                            y.saturating_add(dy),
                            z.saturating_add(dz),
                        ) == PathType::Blocked
                        {
                            return PathType::WaterBorder;
                        }
                    }
                    PathType::Water
                } else {
                    self.walk_path_type(x, y, z)
                }
            }
            _ => self.walk_path_type(x, y, z),
        }
    }
    /// `Creaking.HomeNodeEvaluator.getPathType`: a node more than 32 blocks
    /// (`MAX_DISTANCE_TO_HOME_SQ`) from the heart is blocked, unless it is
    /// closer to the heart than the block the creaking stands in.
    fn beyond_home(&self, x: i32, y: i32, z: i32) -> bool {
        const MAX_DISTANCE_TO_HOME_SQ: f64 = 1024.0;
        let Some(home) = self.mob.home else {
            return false;
        };
        let dist_sqr = |p: [i32; 3]| {
            let d = |a: i32, b: i32| f64::from(a) - f64::from(b);
            let (dx, dy, dz) = (d(home[0], p[0]), d(home[1], p[1]), d(home[2], p[2]));
            dx * dx + dy * dy + dz * dz
        };
        let distance = dist_sqr([x, y, z]);
        distance > MAX_DISTANCE_TO_HOME_SQ && distance >= dist_sqr(self.mob.block_position())
    }
    pub fn walk_path_type(&self, x: i32, y: i32, z: i32) -> PathType {
        let t = self.type_from_state(x, y, z);
        if t == PathType::Open && y > self.w.world.bottom_y() {
            match self.type_from_state(x, y.saturating_sub(1), z) {
                PathType::Open | PathType::Water | PathType::Lava | PathType::Walkable => {
                    PathType::Open
                }
                PathType::Fire => PathType::Fire,
                PathType::Damaging => PathType::Damaging,
                PathType::StickyHoney => PathType::StickyHoney,
                PathType::PowderSnow => PathType::OnTopOfPowderSnow,
                PathType::DamageCautious => PathType::DamageCautious,
                PathType::Trapdoor => PathType::OnTopOfTrapdoor,
                _ if self.w.caches_walk_path_type(&self.fire_tag) => self
                    .w
                    .world
                    .cached_static_path_type(BlockPos::new(x, y, z), || {
                        self.check_neighbours(x, y, z, PathType::Walkable)
                    }),
                _ => self.check_neighbours(x, y, z, PathType::Walkable),
            }
        } else {
            t
        }
    }
    fn check_neighbours(&self, x: i32, y: i32, z: i32, t: PathType) -> PathType {
        if self.neighbourhood_is_inert(x, y, z) {
            return t;
        }
        self.w
            .check_neighbours_with([x, y, z], t, self.resolved, &self.fire_tag, |bx, by, bz| {
                self.block(bx, by, bz)
            })
    }
    /// Whether the 26 neighbours of a position are all in one section none of whose block states
    /// can give a node a neighbour type (a hazard, a fire, water, lava): `check_neighbours_with`
    /// then reads all of them and answers `t`, so none need be read. The section's palette is
    /// asked once; a palette holds every state the section has, and more for states long gone.
    /// Only without mod hooks and a custom fire tag, where a state alone decides.
    fn neighbourhood_is_inert(&self, x: i32, y: i32, z: i32) -> bool {
        if self.w.mob_hooks.is_some() || matches!(self.fire_tag, FireTag::Custom { .. }) {
            return false;
        }
        // The column of the neighbours stays in the chunk, and the three levels in one section.
        if !(1..15).contains(&(x & 15)) || !(1..15).contains(&(z & 15)) {
            return false;
        }
        let Some(chunk) = self.chunk_at(x, z) else {
            return false;
        };
        let (Some((below, _)), Some((above, blocks))) = (
            chunk.section_blocks(y.saturating_sub(1)),
            chunk.section_blocks(y.saturating_add(1)),
        ) else {
            return false;
        };
        let key = (x >> 4, z >> 4);
        if let Some((k, s, inert)) = self.inert_section.get()
            && k == key
            && s == above
        {
            return below == above && inert;
        }
        // A global palette lists every state there is; leave such a section to the reads.
        let inert = blocks.bits() <= 8
            && !blocks.maybe_has(|v| {
                let state = BlockStateId(v);
                let flags = self.resolved.get(v as usize).map_or_else(
                    || data::adjacent_flags_for_facts(self.w.facts.get(state)),
                    ResolvedState::adjacent_flags,
                );
                flags != 0
                    || data::vanilla_adjacent(self.w.classify_state_resolved(
                        state,
                        [x, y, z],
                        self.resolved,
                    ))
                    .is_some()
            });
        self.inert_section.set(Some((key, above, inert)));
        below == above && inert
    }
    fn fly_path_type(&self, x: i32, y: i32, z: i32) -> PathType {
        let mut t = self.type_from_state(x, y, z);
        if t == PathType::Open && y > self.w.world.bottom_y() {
            let below_y = y.saturating_sub(1);
            let below = self.type_from_state(x, below_y, z);
            t = match below {
                PathType::Fire | PathType::Lava => PathType::Fire,
                PathType::Damaging => PathType::Damaging,
                PathType::Cocoa => PathType::Cocoa,
                PathType::Fence => {
                    if [x, below_y, z] != self.mob.block_position() {
                        PathType::Fence
                    } else {
                        t
                    }
                }
                PathType::Walkable | PathType::Open | PathType::Water => PathType::Open,
                _ => PathType::Walkable,
            };
        }
        if t == PathType::Walkable || t == PathType::Open {
            t = self.check_neighbours(x, y, z, t);
        }
        t
    }
    fn mob_on_rail(&self) -> bool {
        if let Some(on_rail) = self.mob_on_rail.get() {
            return on_rail;
        }
        let mp = self.mob.block_position();
        let on_rail = self.path_type(mp[0], mp[1], mp[2]) == PathType::Rail
            || self.path_type(mp[0], mp[1].saturating_sub(1), mp[2]) == PathType::Rail;
        self.mob_on_rail.set(Some(on_rail));
        on_rail
    }
    /// `WalkNodeEvaluator.getPathTypeWithinMobBB`: `u32` bitmask of `PathType`s
    /// across the mob's bounding box (`1u32 << (t as u8)`), plus the unmapped type
    /// at `(x, y, z)` when the box is non-empty.
    fn within_bb(&self, x: i32, y: i32, z: i32) -> (u32, Option<PathType>) {
        let mut mask = 0u32;
        let mut origin = None;
        for dx in 0..self.entity_width {
            for dy in 0..self.entity_height {
                for dz in 0..self.entity_depth {
                    let raw = self.path_type(
                        x.saturating_add(dx),
                        y.saturating_add(dy),
                        z.saturating_add(dz),
                    );
                    if dx == 0 && dy == 0 && dz == 0 {
                        origin = Some(raw);
                    }
                    let mut t = raw;
                    if t == PathType::DoorWoodClosed
                        && self.mob.can_open_doors
                        && self.mob.can_pass_doors
                    {
                        t = PathType::WalkableDoor;
                    }
                    if t == PathType::DoorOpen && !self.mob.can_pass_doors {
                        t = PathType::Blocked;
                    }
                    if t == PathType::Rail && !self.mob_on_rail() {
                        t = PathType::UnpassableRail;
                    }
                    mask |= 1u32 << (t as u8);
                }
            }
        }
        (mask, origin)
    }
    /// WalkNodeEvaluator.getPathTypeOfMob.
    fn path_type_of_mob(&self, x: i32, y: i32, z: i32) -> PathType {
        if let Evaluator::Swim { .. } = self.eval {
            return self.swim_path_type(x, y, z);
        }
        let (mask, origin) = self.within_bb(x, y, z);
        resolve_bb_mask(
            mask,
            || origin.unwrap_or_else(|| self.path_type(x, y, z)),
            self.entity_width,
            |t| self.malus(t),
        )
    }
    fn swim_path_type(&self, x: i32, y: i32, z: i32) -> PathType {
        for xx in x..x.saturating_add(self.entity_width) {
            for yy in y..y.saturating_add(self.entity_height) {
                for zz in z..z.saturating_add(self.entity_depth) {
                    let fluid = self.fluid(xx, yy, zz);
                    if let Some(t) = swim_cell_type(
                        fluid,
                        || {
                            self.pathfindable(
                                xx,
                                yy.saturating_sub(1),
                                zz,
                                PathComputationType::Water,
                            )
                        },
                        || self.is_air(xx, yy, zz),
                    ) {
                        return t;
                    }
                }
            }
        }
        // `SwimNodeEvaluator.getPathTypeOfMob`: with every cell in water, the
        // node is water when its own block is pathfindable for water.
        if self.pathfindable(x, y, z, PathComputationType::Water) {
            PathType::Water
        } else {
            PathType::Blocked
        }
    }
    fn cached(&mut self, x: i32, y: i32, z: i32) -> PathType {
        if let Some(t) = self.types.get(&(x, y, z)) {
            return *t;
        }
        let t = self.path_type_of_mob(x, y, z);
        self.types.insert((x, y, z), t);
        t
    }
    // --- node arena -------------------------------------------------------
    fn node(&mut self, x: i32, y: i32, z: i32) -> u32 {
        if let Some(i) = self.index.get(&(x, y, z)) {
            return *i;
        }
        let i = self.nodes.len() as u32;
        self.nodes.push(Node::new(x, y, z));
        self.index.insert((x, y, z), i);
        i
    }
    fn start_node(&mut self, x: i32, y: i32, z: i32) -> u32 {
        let n = self.node(x, y, z);
        let t = self.cached(x, y, z);
        let m = self.malus(t);
        let node = &mut self.nodes[n as usize];
        node.kind = t;
        node.cost_malus = m;
        n
    }
    fn can_start_at(&mut self, x: i32, y: i32, z: i32) -> bool {
        let t = self.cached(x, y, z);
        if self.eval == Evaluator::Fly {
            return self.malus(t) >= 0.0;
        }
        t != PathType::Open && self.malus(t) >= 0.0
    }
    fn start(&mut self) -> Option<u32> {
        let m: &'a PathMob = self.mob;
        let p = m.position;
        let b = m.bounds();
        let (lo, hi) = (b.min_position(), b.max_position());
        match self.eval {
            Evaluator::Swim { .. } => {
                return Some(self.node(
                    lo.x.floor() as i32,
                    (lo.y + 0.5).floor() as i32,
                    lo.z.floor() as i32,
                ));
            }
            Evaluator::Amphibious { .. } if m.in_water => {
                return Some(self.start_node(
                    lo.x.floor() as i32,
                    (lo.y + 0.5).floor() as i32,
                    lo.z.floor() as i32,
                ));
            }
            Evaluator::Fly => {
                let (bx, bz) = (p.x.floor() as i32, p.z.floor() as i32);
                let mut start_y;
                if m.can_float && m.in_water {
                    start_y = p.y.floor() as i32;
                    while &*self.w.facts.get(self.block(bx, start_y, bz)).name == "minecraft:water"
                    {
                        start_y += 1;
                    }
                } else {
                    start_y = (p.y + 0.5).floor() as i32;
                }
                if !self.can_start_at(bx, start_y, bz)
                    && let Some([cx, cy, cz]) = self.fly_start_candidate(b)
                {
                    return Some(self.start_node(cx, cy, cz));
                }
                return Some(self.start_node(bx, start_y, bz));
            }
            _ => {}
        }
        // WalkNodeEvaluator.getStart
        let (bx, bz) = (p.x.floor() as i32, p.z.floor() as i32);
        let mut start_y = p.y.floor() as i32;
        let fluid_at = |s: &Self, y: i32| s.fluid(bx, y, bz);
        if !(m.stands_on_lava && fluid_at(self, start_y) == Fluid::Lava) {
            if m.can_float && fluid_at(self, start_y) == Fluid::Water {
                while fluid_at(self, start_y) == Fluid::Water {
                    start_y += 1;
                }
                start_y -= 1;
            } else if m.on_ground {
                start_y = (p.y + 0.5).floor() as i32;
            } else {
                let mut y = (p.y + 1.0).floor() as i32;
                while y > self.w.world.bottom_y() {
                    start_y = y;
                    y -= 1;
                    let s = self.block(bx, y, bz);
                    if !self.w.facts.is_air(s)
                        && !self
                            .w
                            .data
                            .pathfindable_in(self.resolved, s, PathComputationType::Land)
                    {
                        break;
                    }
                }
            }
        } else {
            while m.stands_on_lava && fluid_at(self, start_y) == Fluid::Lava {
                start_y += 1;
            }
            start_y -= 1;
        }
        if !self.can_start_at(bx, start_y, bz) {
            for (cx, cz) in [(lo.x, lo.z), (lo.x, hi.z), (hi.x, lo.z), (hi.x, hi.z)] {
                let (cx, cz) = (cx.floor() as i32, cz.floor() as i32);
                if self.can_start_at(cx, start_y, cz) {
                    return Some(self.start_node(cx, start_y, cz));
                }
            }
        }
        Some(self.start_node(bx, start_y, bz))
    }
    /// `FlyNodeEvaluator.iteratePathfindingStartNodeCandidatePositions`, walked
    /// as `getStart` walks it: the first candidate the mob can start at. A box
    /// whose sides average 1 or more tries its four corners at the mob's block
    /// height. A smaller one grows each side to at least 1.1 and tries up to 10
    /// random blocks in that box (`BlockPos.randomBetweenClosed`: x, y, z, one
    /// `nextInt` each from the mob's random), drawn one at a time, so it stops
    /// drawing at the first that passes.
    fn fly_start_candidate(&mut self, b: Aabb) -> Option<[i32; 3]> {
        let (lo, hi) = (b.min_position(), b.max_position());
        if b.average_size() >= 1.0 || self.random.is_none() {
            let by = self.mob.position.y.floor() as i32;
            for (cx, cz) in [(lo.x, lo.z), (lo.x, hi.z), (hi.x, lo.z), (hi.x, hi.z)] {
                let (cx, cz) = (cx.floor() as i32, cz.floor() as i32);
                if self.can_start_at(cx, by, cz) {
                    return Some([cx, by, cz]);
                }
            }
            return None;
        }
        let size = b.size();
        let pad = |side: f64| (f64::from(1.1f32) - side).max(0.0);
        let grown = b.inflate(Vec3::new(pad(size.x), pad(size.y), pad(size.z)));
        let (min, max) = (grown.min_position(), grown.max_position());
        let min = [
            min.x.floor() as i32,
            min.y.floor() as i32,
            min.z.floor() as i32,
        ];
        let max = [
            max.x.floor() as i32,
            max.y.floor() as i32,
            max.z.floor() as i32,
        ];
        for _ in 0..10 {
            let random = self.random.as_deref_mut()?;
            let mut draw = |axis: usize| {
                min[axis]
                    + random
                        .next_int_bound(max[axis] - min[axis] + 1)
                        .unwrap_or(0)
            };
            let candidate = [draw(0), draw(1), draw(2)];
            if self.can_start_at(candidate[0], candidate[1], candidate[2]) {
                return Some(candidate);
            }
        }
        None
    }
    // --- walking neighbours ----------------------------------------------
    fn node_update_max(&mut self, x: i32, y: i32, z: i32, t: PathType, cost: f32) -> u32 {
        let n = self.node(x, y, z);
        let node = &mut self.nodes[n as usize];
        node.kind = t;
        node.cost_malus = node.cost_malus.max(cost);
        n
    }
    fn blocked_node(&mut self, x: i32, y: i32, z: i32) -> u32 {
        let n = self.node(x, y, z);
        let node = &mut self.nodes[n as usize];
        node.kind = PathType::Blocked;
        node.cost_malus = -1.0;
        n
    }
    fn closed_node(&mut self, x: i32, y: i32, z: i32, t: PathType) -> u32 {
        let n = self.node(x, y, z);
        let node = &mut self.nodes[n as usize];
        node.closed = true;
        node.kind = t;
        node.cost_malus = t.malus();
        n
    }
    fn jump_height(&self) -> f64 {
        f64::from(self.mob.max_up_step).max(1.125)
    }
    fn partial_collision(t: PathType) -> bool {
        matches!(
            t,
            PathType::Fence | PathType::DoorWoodClosed | PathType::DoorIronClosed
        )
    }
    fn can_reach_without_collision(&mut self, n: u32) -> bool {
        let (nx, ny, nz) = {
            let node = &self.nodes[n as usize];
            (node.x, node.y, node.z)
        };
        let mut bb = self.mob.bounds();
        let size = {
            let (lo, hi) = (bb.min_position(), bb.max_position());
            ((hi.x - lo.x) + (hi.y - lo.y) + (hi.z - lo.z)) / 3.0
        };
        let (lo, hi) = (bb.min_position(), bb.max_position());
        let p = self.mob.position;
        let mut delta = Vec3::new(
            f64::from(nx) - p.x + (hi.x - lo.x) / 2.0,
            f64::from(ny) - p.y + (hi.y - lo.y) / 2.0,
            f64::from(nz) - p.z + (hi.z - lo.z) / 2.0,
        );
        let len = (delta.x * delta.x + delta.y * delta.y + delta.z * delta.z).sqrt();
        let steps = collision_steps(len, size);
        delta = Vec3::new(
            delta.x / f64::from(steps),
            delta.y / f64::from(steps),
            delta.z / f64::from(steps),
        );
        for _ in 1..=steps {
            bb = bb.move_by(delta);
            if self.has_collisions(bb) {
                return false;
            }
        }
        true
    }
    fn find_accepted(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        jump: i32,
        node_height: f64,
        dir: (i32, i32),
        current: PathType,
    ) -> Option<u32> {
        let amphibious = matches!(self.eval, Evaluator::Amphibious { .. });
        let max_y_target = self.floor_level(x, y, z);
        if max_y_target - node_height > self.jump_height() {
            return None;
        }
        let t = self.cached(x, y, z);
        let cost = self.malus(t);
        let mut best = None;
        if cost >= 0.0 {
            best = Some(self.node_update_max(x, y, z, t, cost));
        }
        if Self::partial_collision(current)
            && let Some(b) = best
            && self.nodes[b as usize].cost_malus >= 0.0
            && !self.can_reach_without_collision(b)
        {
            best = None;
        }
        if t == PathType::Walkable || (amphibious && t == PathType::Water) {
            return best;
        }
        let best_cost_negative = best.is_none_or(|b| self.nodes[b as usize].cost_malus < 0.0);
        if best_cost_negative
            && jump > 0
            && (t != PathType::Fence || self.mob.can_walk_over_fences)
            && t != PathType::UnpassableRail
            && t != PathType::Trapdoor
            && t != PathType::PowderSnow
        {
            best = self.try_jump_on(x, y, z, jump, node_height, dir, current);
        } else if !amphibious && t == PathType::Water && !self.mob.can_float {
            best = self.first_non_water_below(x, y, z, best);
        } else if t == PathType::Open {
            best = Some(self.first_ground_below(x, y, z));
        } else if Self::partial_collision(t) && best.is_none() {
            best = Some(self.closed_node(x, y, z, t));
        }
        best
    }
    fn try_jump_on(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        jump: i32,
        node_height: f64,
        dir: (i32, i32),
        current: PathType,
    ) -> Option<u32> {
        let above = self.find_accepted(x, y + 1, z, jump - 1, node_height, dir, current)?;
        if self.mob.width >= 1.0 {
            return Some(above);
        }
        let (ak, ax, ay, az) = {
            let n = &self.nodes[above as usize];
            (n.kind, n.x, n.y, n.z)
        };
        if ak != PathType::Open && ak != PathType::Walkable {
            return Some(above);
        }
        let cx = f64::from(x - dir.0) + 0.5;
        let cz = f64::from(z - dir.1) + 0.5;
        let half = f64::from(self.mob.width) / 2.0;
        let grow = Aabb::new(
            Vec3::new(
                cx - half,
                self.floor_level(cx.floor() as i32, y + 1, cz.floor() as i32) + 0.001,
                cz - half,
            ),
            Vec3::new(
                cx + half,
                f64::from(self.mob.height) + self.floor_level(ax, ay, az) - 0.002,
                cz + half,
            ),
        );
        if self.has_collisions(grow) {
            None
        } else {
            Some(above)
        }
    }
    fn first_non_water_below(
        &mut self,
        x: i32,
        mut y: i32,
        z: i32,
        mut best: Option<u32>,
    ) -> Option<u32> {
        y -= 1;
        while y > self.w.world.bottom_y() {
            let t = self.cached(x, y, z);
            if t != PathType::Water {
                return best;
            }
            let m = self.malus(t);
            best = Some(self.node_update_max(x, y, z, t, m));
            y -= 1;
        }
        best
    }
    fn first_ground_below(&mut self, x: i32, y: i32, z: i32) -> u32 {
        let mut cy = y - 1;
        while cy >= self.w.world.bottom_y() {
            if y - cy > self.mob.max_fall_distance {
                return self.blocked_node(x, cy, z);
            }
            let t = self.cached(x, cy, z);
            let cost = self.malus(t);
            if t != PathType::Open {
                if cost >= 0.0 {
                    return self.node_update_max(x, cy, z, t, cost);
                }
                return self.blocked_node(x, cy, z);
            }
            cy -= 1;
        }
        self.blocked_node(x, y, z)
    }
    fn neighbor_valid(&self, n: Option<u32>, current: u32) -> bool {
        n.is_some_and(|n| {
            let node = &self.nodes[n as usize];
            !node.closed
                && (node.cost_malus >= 0.0 || self.nodes[current as usize].cost_malus < 0.0)
        })
    }
    fn diagonal_pair_valid(&self, pos: u32, ew: Option<u32>, ns: Option<u32>) -> bool {
        let (Some(ew), Some(ns)) = (ew, ns) else {
            return false;
        };
        let (p, e, n) = (
            &self.nodes[pos as usize],
            &self.nodes[ew as usize],
            &self.nodes[ns as usize],
        );
        if n.y > p.y || e.y > p.y {
            return false;
        }
        if e.kind == PathType::WalkableDoor || n.kind == PathType::WalkableDoor {
            return false;
        }
        if self.mob.width > 1.0 && (e.cost_malus > 0.0 || n.cost_malus > 0.0) {
            return false;
        }
        let between_posts = n.kind == PathType::Fence
            && e.kind == PathType::Fence
            && f64::from(self.mob.width) < 0.5;
        (n.y < p.y || n.cost_malus >= 0.0 || between_posts)
            && (e.y < p.y || e.cost_malus >= 0.0 || between_posts)
    }
    fn diagonal_valid(&self, d: Option<u32>) -> bool {
        d.is_some_and(|d| {
            let n = &self.nodes[d as usize];
            !n.closed && n.kind != PathType::WalkableDoor && n.cost_malus >= 0.0
        })
    }
    fn walk_neighbors(&mut self, pos: u32, out: &mut Neighbors) {
        let (px, py, pz) = {
            let n = &self.nodes[pos as usize];
            (n.x, n.y, n.z)
        };
        let above = self.cached(px, py + 1, pz);
        let current = self.cached(px, py, pz);
        let mut jump = 0;
        if self.malus(above) >= 0.0 && current != PathType::StickyHoney {
            jump = self.mob.max_up_step.max(1.0).floor() as i32;
        }
        let height = self.floor_level(px, py, pz);
        // Direction.Plane.HORIZONTAL: north, east, south, west; 2D index S=0 W=1 N=2 E=3.
        const DIRS: [(i32, i32, usize); 4] = [(0, -1, 2), (1, 0, 3), (0, 1, 0), (-1, 0, 1)];
        let mut by2d: [Option<u32>; 4] = [None; 4];
        for (dx, dz, i2) in DIRS {
            let n = self.find_accepted(px + dx, py, pz + dz, jump, height, (dx, dz), current);
            by2d[i2] = n;
            if self.neighbor_valid(n, pos) {
                out.push(n.unwrap_or_default());
            }
        }
        // Clockwise of north is east, of east south, of south west, of west north.
        let clockwise = |i2: usize| match i2 {
            2 => 3,
            3 => 0,
            0 => 1,
            _ => 2,
        };
        for (dx, dz, i2) in DIRS {
            let c = clockwise(i2);
            let (cdx, cdz) = match c {
                0 => (0, 1),
                1 => (-1, 0),
                2 => (0, -1),
                _ => (1, 0),
            };
            if self.diagonal_pair_valid(pos, by2d[i2], by2d[c]) {
                let d = self.find_accepted(
                    px + dx + cdx,
                    py,
                    pz + dz + cdz,
                    jump,
                    height,
                    (dx, dz),
                    current,
                );
                if self.diagonal_valid(d) {
                    out.push(d.unwrap_or_default());
                }
            }
        }
        if let Evaluator::Amphibious { prefers_shallow } = self.eval {
            let up = self.find_accepted(px, py + 1, pz, (jump - 1).max(0), height, (0, 0), current);
            let down = self.find_accepted(px, py - 1, pz, jump, height, (0, 0), current);
            if self.neighbor_valid(up, pos)
                && up.is_some_and(|u| self.nodes[u as usize].kind == PathType::Water)
            {
                out.push(up.unwrap_or_default());
            }
            if self.neighbor_valid(down, pos)
                && down.is_some_and(|d| self.nodes[d as usize].kind == PathType::Water)
                && current != PathType::Trapdoor
            {
                out.push(down.unwrap_or_default());
            }
            if prefers_shallow {
                for &n in out.as_slice() {
                    let node = &mut self.nodes[n as usize];
                    if node.kind == PathType::Water && node.y < self.w.sea_level - 10 {
                        node.cost_malus += 1.0;
                    }
                }
            }
        }
    }
    // --- swimming / flying neighbours ------------------------------------
    fn swim_accepted(&mut self, x: i32, y: i32, z: i32) -> Option<u32> {
        let breach = matches!(self.eval, Evaluator::Swim { breach: true });
        let t = self.cached(x, y, z);
        if (breach && t == PathType::Breach) || t == PathType::Water {
            let cost = self.malus(t);
            if cost >= 0.0 {
                let n = self.node_update_max(x, y, z, t, cost);
                if self.fluid(x, y, z) == Fluid::None {
                    self.nodes[n as usize].cost_malus += 8.0;
                }
                return Some(n);
            }
        }
        None
    }
    fn swim_neighbors(&mut self, pos: u32, out: &mut Neighbors) {
        let (px, py, pz) = {
            let n = &self.nodes[pos as usize];
            (n.x, n.y, n.z)
        };
        let open = |s: &Self, n: Option<u32>| n.is_some_and(|n| !s.nodes[n as usize].closed);
        let malus =
            |s: &Self, n: Option<u32>| n.is_some_and(|n| s.nodes[n as usize].cost_malus >= 0.0);
        // Direction.values(): down, up, north, south, west, east.
        let dirs = [
            (0, -1, 0),
            (0, 1, 0),
            (0, 0, -1),
            (0, 0, 1),
            (-1, 0, 0),
            (1, 0, 0),
        ];
        let mut by_dir: [Option<u32>; 6] = [None; 6];
        for (slot, (dx, dy, dz)) in by_dir.iter_mut().zip(dirs) {
            let n = self.swim_accepted(px + dx, py + dy, pz + dz);
            *slot = n;
            if open(self, n) {
                out.push(n.unwrap_or_default());
            }
        }
        for (a, b, dx, dz, cx, cz) in [
            (2usize, 5usize, 0i32, -1i32, 1i32, 0i32),
            (5usize, 3usize, 1i32, 0i32, 0i32, 1i32),
            (3usize, 4usize, 0i32, 1i32, -1i32, 0i32),
            (4usize, 2usize, -1i32, 0i32, 0i32, -1i32),
        ] {
            if malus(self, by_dir[a]) && malus(self, by_dir[b]) {
                let d = self.swim_accepted(px + dx + cx, py, pz + dz + cz);
                if open(self, d) {
                    out.push(d.unwrap_or_default());
                }
            }
        }
    }
    fn fly_accepted(&mut self, x: i32, y: i32, z: i32) -> Option<u32> {
        let t = self.cached(x, y, z);
        let cost = self.malus(t);
        if cost >= 0.0 {
            let n = self.node_update_max(x, y, z, t, cost);
            if t == PathType::Walkable {
                self.nodes[n as usize].cost_malus += 1.0;
            }
            return Some(n);
        }
        None
    }
    fn fly_neighbors(&mut self, pos: u32, out: &mut Neighbors) {
        let (px, py, pz) = {
            let n = &self.nodes[pos as usize];
            (n.x, n.y, n.z)
        };
        let f = |s: &mut Self, dx: i32, dy: i32, dz: i32| s.fly_accepted(px + dx, py + dy, pz + dz);
        let open = |s: &Self, n: Option<u32>| n.is_some_and(|n| !s.nodes[n as usize].closed);
        let m = |s: &Self, n: Option<u32>| n.is_some_and(|n| s.nodes[n as usize].cost_malus >= 0.0);
        let south = f(self, 0, 0, 1);
        let west = f(self, -1, 0, 0);
        let east = f(self, 1, 0, 0);
        let north = f(self, 0, 0, -1);
        let up = f(self, 0, 1, 0);
        let down = f(self, 0, -1, 0);
        for n in [south, west, east, north, up, down] {
            if open(self, n) {
                out.push(n.unwrap_or_default());
            }
        }
        let push = |s: &mut Self, n: Option<u32>, ok: bool, out: &mut Neighbors| {
            if open(s, n) && ok {
                out.push(n.unwrap_or_default());
            }
        };
        let south_up = f(self, 0, 1, 1);
        let ok = m(self, south) && m(self, up);
        push(self, south_up, ok, out);
        let west_up = f(self, -1, 1, 0);
        let ok = m(self, west) && m(self, up);
        push(self, west_up, ok, out);
        let east_up = f(self, 1, 1, 0);
        let ok = m(self, east) && m(self, up);
        push(self, east_up, ok, out);
        let north_up = f(self, 0, 1, -1);
        let ok = m(self, north) && m(self, up);
        push(self, north_up, ok, out);
        let south_down = f(self, 0, -1, 1);
        let ok = m(self, south) && m(self, down);
        push(self, south_down, ok, out);
        let west_down = f(self, -1, -1, 0);
        let ok = m(self, west) && m(self, down);
        push(self, west_down, ok, out);
        let east_down = f(self, 1, -1, 0);
        let ok = m(self, east) && m(self, down);
        push(self, east_down, ok, out);
        let north_down = f(self, 0, -1, -1);
        let ok = m(self, north) && m(self, down);
        push(self, north_down, ok, out);
        let north_east = f(self, 1, 0, -1);
        let ok = m(self, north) && m(self, east);
        push(self, north_east, ok, out);
        let south_east = f(self, 1, 0, 1);
        let ok = m(self, south) && m(self, east);
        push(self, south_east, ok, out);
        let north_west = f(self, -1, 0, -1);
        let ok = m(self, north) && m(self, west);
        push(self, north_west, ok, out);
        let south_west = f(self, -1, 0, 1);
        let ok = m(self, south) && m(self, west);
        push(self, south_west, ok, out);
        let neu = f(self, 1, 1, -1);
        let ok = m(self, north_east)
            && m(self, north)
            && m(self, east)
            && m(self, up)
            && m(self, north_up)
            && m(self, east_up);
        push(self, neu, ok, out);
        let seu = f(self, 1, 1, 1);
        let ok = m(self, south_east)
            && m(self, south)
            && m(self, east)
            && m(self, up)
            && m(self, south_up)
            && m(self, east_up);
        push(self, seu, ok, out);
        let nwu = f(self, -1, 1, -1);
        let ok = m(self, north_west)
            && m(self, north)
            && m(self, west)
            && m(self, up)
            && m(self, north_up)
            && m(self, west_up);
        push(self, nwu, ok, out);
        let swu = f(self, -1, 1, 1);
        let ok = m(self, south_west)
            && m(self, south)
            && m(self, west)
            && m(self, up)
            && m(self, south_up)
            && m(self, west_up);
        push(self, swu, ok, out);
        let ned = f(self, 1, -1, -1);
        let ok = m(self, north_east)
            && m(self, north)
            && m(self, east)
            && m(self, down)
            && m(self, north_down)
            && m(self, east_down);
        push(self, ned, ok, out);
        let sed = f(self, 1, -1, 1);
        let ok = m(self, south_east)
            && m(self, south)
            && m(self, east)
            && m(self, down)
            && m(self, south_down)
            && m(self, east_down);
        push(self, sed, ok, out);
        let nwd = f(self, -1, -1, -1);
        let ok = m(self, north_west)
            && m(self, north)
            && m(self, west)
            && m(self, down)
            && m(self, north_down)
            && m(self, west_down);
        push(self, nwd, ok, out);
        let swd = f(self, -1, -1, 1);
        let ok = m(self, south_west)
            && m(self, south)
            && m(self, west)
            && m(self, down)
            && m(self, south_down)
            && m(self, west_down);
        push(self, swd, ok, out);
    }
    // --- PathFinder.findPath ------------------------------------------------
    fn best_h(&self, n: u32, targets: &mut [Target]) -> f32 {
        let mut best = f32::MAX;
        let node = &self.nodes[n as usize];
        for t in targets.iter_mut() {
            let h = node.distance(t.x, t.y, t.z);
            if h < t.best_h {
                t.best_h = h;
                t.best = Some(n);
            }
            best = best.min(h);
        }
        best
    }
    /// PathFinder.findPath over several target positions.
    pub fn find(
        mut self,
        positions: &[[i32; 3]],
        max_path_length: f32,
        reach_range: i32,
        max_visited: i32,
    ) -> Option<Path> {
        let from = self.start()?;
        let mut targets: SmallVec<[Target; 4]> = positions
            .iter()
            .map(|p| {
                // AmphibiousNodeEvaluator.getTarget floors y + 0.5 (the same block).
                let n = self.node(p[0], p[1], p[2]);
                let node = &self.nodes[n as usize];
                Target {
                    x: node.x,
                    y: node.y,
                    z: node.z,
                    best_h: f32::MAX,
                    best: None,
                    reached: false,
                    pos: *p,
                }
            })
            .collect();
        self.nodes[from as usize].g = 0.0;
        let h = self.best_h(from, &mut targets);
        self.nodes[from as usize].h = h;
        self.nodes[from as usize].f = h;
        self.heap.clear();
        self.heap.insert(&mut self.nodes, from);
        let mut count = 0;
        let mut neighbors = Neighbors::new();
        let (fx, fy, fz) = {
            let n = &self.nodes[from as usize];
            (n.x, n.y, n.z)
        };
        while !self.heap.is_empty() {
            count += 1;
            if count >= max_visited {
                break;
            }
            let current = self.heap.pop(&mut self.nodes);
            self.nodes[current as usize].closed = true;
            let mut any = false;
            for t in targets.iter_mut() {
                if self.nodes[current as usize].manhattan(t.x, t.y, t.z) <= reach_range as f32 {
                    t.reached = true;
                    any = true;
                }
            }
            if any {
                break;
            }
            if self.nodes[current as usize].distance(fx, fy, fz) >= max_path_length {
                continue;
            }
            neighbors.clear();
            match self.eval {
                Evaluator::Walk | Evaluator::Amphibious { .. } => {
                    self.walk_neighbors(current, &mut neighbors)
                }
                Evaluator::Swim { .. } => self.swim_neighbors(current, &mut neighbors),
                Evaluator::Fly => self.fly_neighbors(current, &mut neighbors),
            }
            for &neighbor in neighbors.as_slice() {
                let (cx, cy, cz, cg, cw) = {
                    let c = &self.nodes[current as usize];
                    (c.x, c.y, c.z, c.g, c.walked)
                };
                // `PathFinder.distance(current, neighbor)`.
                let distance = if self.horizontal_step_cost {
                    self.nodes[neighbor as usize].distance_xz(cx, cz)
                } else {
                    self.nodes[neighbor as usize].distance(cx, cy, cz)
                };
                let walked = cw + distance;
                self.nodes[neighbor as usize].walked = walked;
                let tentative = cg + distance + self.nodes[neighbor as usize].cost_malus;
                let in_open = self.nodes[neighbor as usize].heap >= 0;
                if walked < max_path_length
                    && (!in_open || tentative < self.nodes[neighbor as usize].g)
                {
                    self.nodes[neighbor as usize].came_from = Some(current);
                    self.nodes[neighbor as usize].g = tentative;
                    let h = self.best_h(neighbor, &mut targets) * 1.5;
                    self.nodes[neighbor as usize].h = h;
                    if in_open {
                        self.heap
                            .change_cost(&mut self.nodes, neighbor, tentative + h);
                    } else {
                        self.nodes[neighbor as usize].f = tentative + h;
                        self.heap.insert(&mut self.nodes, neighbor);
                    }
                }
            }
        }
        let measure = |s: &Self, t: &Target| -> Option<(usize, f32)> {
            let best = t.best?;
            let end = &s.nodes[best as usize];
            let dist = ((end.x - t.pos[0]).abs()
                + (end.y - t.pos[1]).abs()
                + (end.z - t.pos[2]).abs()) as f32;
            let mut len = 1usize;
            let mut n = best;
            while let Some(c) = s.nodes[n as usize].came_from {
                len += 1;
                n = c;
            }
            Some((len, dist))
        };
        let build = |s: &Self, t: &Target, len: usize, reached: bool| -> Path {
            let mut n = t.best.expect("measured target has best node");
            let mut nodes = Vec::with_capacity(len);
            loop {
                let node = &s.nodes[n as usize];
                nodes.push(PathNode {
                    x: node.x,
                    y: node.y,
                    z: node.z,
                    kind: node.kind,
                });
                match node.came_from {
                    Some(c) => n = c,
                    None => break,
                }
            }
            nodes.reverse();
            Path::new(nodes, t.pos, reached)
        };
        if targets.iter().any(|t| t.reached) {
            targets
                .iter()
                .filter(|t| t.reached)
                .filter_map(|t| measure(&self, t).map(|(len, _)| (t, len)))
                .min_by_key(|&(_, len)| len)
                .map(|(t, len)| build(&self, t, len, true))
        } else {
            targets
                .iter()
                .filter_map(|t| measure(&self, t).map(|(len, dist)| (t, len, dist)))
                .min_by(|a, b| a.2.total_cmp(&b.2).then(a.1.cmp(&b.1)))
                .map(|(t, len, _)| build(&self, t, len, false))
        }
    }
}

// The smallest natural mob mean size (baby bee: 0.2666...) at minimum
// minecraft:scale (0.0625) still exceeds 1/64. Preserve vanilla subdivision
// counts above that conservative boundary, even for long airborne-start legs.
// Only smaller mod boxes need a work cap to avoid a saturated i32 loop.
fn collision_steps(length: f64, box_size: f64) -> i32 {
    if !box_size.is_finite() || box_size <= 0.0 {
        return 1;
    }
    let steps = (length / box_size).ceil().max(1.0);
    if box_size < 1.0 / 64.0 {
        steps.min(16_384.0) as i32
    } else {
        steps as i32
    }
}

#[cfg(test)]
mod tests;
