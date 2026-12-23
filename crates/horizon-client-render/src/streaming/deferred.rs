//! Which sections may be meshed as their visibility alone, their geometry left
//! until cave culling reaches them (`gfx::deferred`).
use super::Streaming;
use crate::{
    fast_hash::{FxHashMap, FxHashSet},
    gfx::JoinedFrusta,
    section_mask::SectionMask,
    world::World,
};
use glam::DVec3;
use std::time::{Duration, Instant};

/// How long cave culling stays off before the waiting sections are all meshed: a camera
/// that clips into a block for a moment must not mesh the whole view.
const OFF_FOR: Duration = Duration::from_millis(500);

/// Columns this near the centre (in chunks) are always meshed in full. Eight
/// chunks is what the fastest flight takes a few seconds to cross, far longer
/// than a graph search and a mesh job, and holds about 2,000 of the 33,000
/// sections a render distance of 32 meshes.
pub const NEAR_CHUNKS: i32 = 8;

#[derive(Default)]
pub(super) struct Deferral {
    pub(super) on: bool,
    pub(super) center: (i32, i32),
    /// Since when cave culling has been off.
    culling_off: Option<Instant>,
    /// It has been off for `OFF_FOR`.
    gone: bool,
    /// Sections that were given a full mesh job or woken: never deferred again,
    /// as the renderer may hold their geometry.
    pub(super) built: FxHashMap<(i32, i32), SectionMask>,
    /// The last frame's camera and what it sees.
    view: Option<(DVec3, JoinedFrusta)>,
}

impl Deferral {
    fn far(&self, x: i32, z: i32) -> bool {
        let away = |at: i32, center: i32| (i64::from(at) - i64::from(center)).pow(2);
        away(x, self.center.0) + away(z, self.center.1) > i64::from(NEAR_CHUNKS).pow(2)
    }
    /// Whether the job for section `sy` of column (x, z) may answer with its
    /// visibility alone; one that may not is remembered as built.
    pub(super) fn job(&mut self, x: i32, sy: i32, z: i32) -> bool {
        if self.on
            && self.far(x, z)
            && !self
                .built
                .get(&(x, z))
                .is_some_and(|m| m.contains(sy as usize))
        {
            return true;
        }
        self.keep(x, sy, z);
        false
    }
    fn culling_gone(&mut self, culling: bool, now: Instant) -> bool {
        if culling {
            self.culling_off = None;
        }
        self.gone = !culling && now.duration_since(*self.culling_off.get_or_insert(now)) >= OFF_FOR;
        self.gone
    }
    pub(super) fn keep(&mut self, x: i32, sy: i32, z: i32) {
        self.built.entry((x, z)).or_default().insert(sy as usize);
    }
    /// When a jump of the camera wakes more than the workers have `room` for,
    /// what it sees is meshed first: far columns out of view, `meshed` before,
    /// leave the `candidates` (and stay dirty) while the others fill the room.
    pub(super) fn seen_first(
        &self,
        candidates: &mut Vec<(i64, i32, i32, SectionMask)>,
        room: usize,
        meshed: &FxHashSet<(i32, i32)>,
        world: &World,
    ) {
        let Some((camera, view)) = self.view else {
            return;
        };
        let sections =
            |of: &[(i64, i32, i32, SectionMask)]| -> usize { of.iter().map(|c| c.3.len()).sum() };
        if sections(candidates) <= room {
            return;
        }
        let (low, high) = (world.layout().min_y(), world.layout().max_y());
        let seen = |x, z| {
            let min = DVec3::new(f64::from(x) * 16.0, f64::from(low), f64::from(z) * 16.0);
            let max = DVec3::new(min.x + 16.0, f64::from(high), min.z + 16.0);
            view.intersects((min - camera).as_vec3(), (max - camera).as_vec3())
        };
        let mut first = candidates.clone();
        first.retain(|&(_, x, z, _)| !self.far(x, z) || !meshed.contains(&(x, z)) || seen(x, z));
        if sections(&first) >= room {
            *candidates = first;
        }
    }
}

impl Streaming {
    /// Whether far sections' geometry may wait for cave culling, from now on:
    /// not once it has been off for a while.
    pub fn defer_hidden(&mut self, on: bool) {
        self.deferral.on = on && !self.deferral.gone;
        self.deferral.center = self.center;
    }
    /// Whether cave culling, on or off this frame, has been off long enough that
    /// every waiting section is needed.
    pub fn cave_culling_gone(&mut self, culling: bool) -> bool {
        self.deferral.culling_gone(culling, Instant::now())
    }
    /// What this frame's `camera` sees, to be meshed first (`Deferral::seen_first`).
    pub fn set_view(&mut self, camera: DVec3, view: Option<JoinedFrusta>) {
        self.deferral.view = view.map(|view| (camera, view));
    }
    /// Cave culling reached a section whose geometry waited: mesh it.
    pub fn wake_deferred(&mut self, world: &mut World, (x, sy, z): (i32, i32, i32)) {
        self.deferral.keep(x, sy, z);
        world.dirty_sections.insert((x, sy, z));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_far_sections_never_meshed_wait_and_only_while_on() {
        let mut deferral = Deferral::default();
        assert!(!deferral.job(20, 0, 0), "off");
        deferral.on = true;
        assert!(!deferral.job(20, 0, 0), "built while off");
        assert!(!deferral.job(8, 0, 0), "eight chunks out is near");
        assert!(deferral.job(9, 0, 0));
        assert!(deferral.job(9, 0, 0), "still waiting");
        deferral.keep(9, 0, 0);
        assert!(!deferral.job(9, 0, 0), "woken");
    }

    #[test]
    fn far_sections_in_view_are_meshed_first_while_they_fill_the_room() {
        use crate::gfx::Frustum;
        let world = World::new(horizon_world::registry::BlockStateId(0), 0);
        // Sees the 40 chunks east of the camera, and nothing west of it.
        let east = Frustum::boxed(
            glam::Vec3::new(0.0, -500.0, -8.0),
            glam::Vec3::new(640.0, 500.0, 8.0),
        );
        let deferral = Deferral {
            view: Some((DVec3::new(8.0, 64.0, 8.0), JoinedFrusta::new(east, []))),
            ..Default::default()
        };
        // Two sections each: near and far on both sides, and one never meshed.
        let columns = [(-20, 0), (20, 0), (-4, 0), (-21, 0), (21, 0)];
        let meshed = FxHashSet::from_iter(columns.into_iter().filter(|&c| c != (-21, 0)));
        let kept = |room| {
            let mut candidates =
                Vec::from(columns.map(|(x, z)| (i64::from(x * x), x, z, SectionMask::below(2))));
            deferral.seen_first(&mut candidates, room, &meshed, &world);
            let mut kept: Vec<i32> = candidates.iter().map(|c| c.1).collect();
            kept.sort_unstable();
            kept
        };
        let all = vec![-21, -20, -4, 20, 21];
        assert_eq!(kept(8), [-21, -4, 20, 21], "one behind waits");
        assert_eq!(kept(9), all, "the others leave room");
        assert_eq!(kept(10), all, "all fit");
    }

    #[test]
    fn a_camera_in_a_block_for_a_moment_does_not_end_cave_culling() {
        let mut deferral = Deferral::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert!(!deferral.culling_gone(false, at(0)));
        assert!(!deferral.culling_gone(false, at(400)));
        assert!(!deferral.culling_gone(true, at(450)));
        assert!(!deferral.culling_gone(false, at(600)));
        assert!(deferral.culling_gone(false, at(1100)));
    }
}
