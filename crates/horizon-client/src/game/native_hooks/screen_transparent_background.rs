use super::*;
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;

/// The blurred regions a frame draws (`DrawContext::blur_region`): each copies part of the frame
/// and runs six passes over it, and a composite of the whole frame in layered HDR.
const BLUR_REGIONS_PER_FRAME: u32 = 4;

/// Counts a frame's blurred regions over all mods.
#[derive(Default)]
pub(in crate::game) struct BlurRegions {
    taken: Cell<u32>,
    /// The mods whose refused region was logged.
    logged: RefCell<BTreeSet<&'static str>>,
}
impl BlurRegions {
    pub(in crate::game) fn begin_frame(&self) {
        self.taken.set(0);
    }
    /// Takes one of the frame's regions: false when none is left, logged once for each mod.
    fn take(&self) -> bool {
        let taken = self.taken.get();
        if taken < BLUR_REGIONS_PER_FRAME {
            self.taken.set(taken + 1);
            return true;
        }
        let id = mod_api::content::crash::current_native_mod().unwrap_or("unknown");
        if self.logged.borrow_mut().insert(id) {
            log::warn!(
                "mod {id}: blur_region refused, a frame blurs {BLUR_REGIONS_PER_FRAME} regions at most"
            );
        }
        false
    }
}

/// The hook points. Each does nothing in Horizon.
impl Game<'_> {
    /// `Screen.extractTransparentBackground`: draws the translucent dark background
    /// behind an in-game screen (inventory, container, creative, book, sign, editor).
    /// Set `canceled` (or return `Flow::Cancel`) to suppress the vanilla dark gradient,
    /// allowing a mod to draw its own background or apply menu background blur
    /// via `Host::apply_screen_blur`. API @API:screen_transparent_background@.
    pub(in crate::game) fn native_screen_transparent_background(
        &self,
        screen: &str,
        batch: &mut HudBatch,
        canceled: &mut bool,
    ) {
        self.fire_screen_transparent_background(screen, batch, canceled);
    }
}

/// Helpers for native mods, kept as stable as the hook points.
// Native mods use these; nothing in Horizon does.
#[allow(dead_code)]
impl Game<'_> {
    /// Requests vanilla's menu background blur for this frame, with a per-frame guard
    /// so blur is applied at most once per frame. Returns true if blur was newly
    /// requested this frame, or false if it was already applied/requested this frame.
    /// API @API:screen_transparent_background@.
    pub(in crate::game) fn apply_screen_blur(&self) -> bool {
        if self.screen_blur_requested.get() {
            return false;
        }
        self.screen_blur_requested.set(true);
        true
    }
    /// The user's configured menu background blur radius (`menuBackgroundBlurriness` in options.txt,
    /// usually 0.0 to 10.0; default 5.0). 0.0 means blur is turned off. API @API:screen_transparent_background@.
    pub(in crate::game) fn menu_blur_radius(&self) -> f32 {
        self.settings.menu_blur as f32
    }
    /// `GuiGraphics.blurBeforeThisStratum`: the vertices drawn so far in `batch` are the blurred
    /// background (`HudBatch::blur_at`, as `Screen.extractBlurredBackground` marks the in-game HUD),
    /// and this frame asks for the menu blur (`menu_blur`). API @API:screen_transparent_background@.
    pub(in crate::game) fn native_blur_behind(&self, batch: &mut HudBatch) {
        batch.blur_at = batch.vertices.len() as u32;
        self.screen_blur_requested.set(true);
    }
    /// [`mod_api::DrawContext::blur_region`]: a rounded rectangle of `batch` that blurs what was
    /// drawn before it (`HudBatch::blur_region`). API @API:screen_transparent_background@.
    pub(in crate::game) fn native_blur_region(
        &self,
        batch: &mut HudBatch,
        rect: [f32; 4],
        corner_radius: f32,
        strength: Option<f32>,
    ) -> bool {
        let strength = strength.unwrap_or_else(|| self.menu_blur_radius());
        let finite = |v: f32| v.is_finite();
        let [x, y, w, h] = rect;
        // Bound mask arithmetic so squared distances cannot overflow the shader.
        const MAX_COORD: f32 = 1.0e15;
        if !rect.into_iter().all(|v| finite(v) && v.abs() <= MAX_COORD)
            || !(finite(x + w) && finite(y + h))
            || !(finite(corner_radius) && finite(strength))
            || !(w > 0.0 && h > 0.0 && strength >= 1.0)
        {
            return false;
        }
        if !self.blur_regions.take() {
            return false;
        }
        batch.blur_region(rect, corner_radius, strength.min(64.0));
        true
    }
    /// `Screen.extractMenuBackground`: draws the tiled menu background (32x32) across `rect`
    /// (`[x, y, w, h]` in GUI pixels). If `in_world` is true, uses the dark translucent
    /// texture (`gui/inworld_menu_background`); otherwise uses the opaque dirt-like
    /// texture (`gui/menu_background`). API @API:screen_transparent_background@.
    pub(in crate::game) fn native_draw_menu_background(
        &self,
        batch: &mut HudBatch,
        rect: [f32; 4],
        in_world: bool,
    ) {
        let [x, y, w, h] = rect;
        horizon_client::ui::menu_background(batch, &self.gui.atlas, x, y, w, h, in_world);
    }
    /// Repeats sprite `sprite` across `rect` (`[x, y, w, h]` in GUI pixels) with each tile
    /// sized `size` GUI pixels square, tinted by `argb`. False when the sprite is not in the HUD atlas.
    /// API @API:screen_transparent_background@.
    pub(in crate::game) fn native_tiled_sprite(
        &self,
        batch: &mut HudBatch,
        sprite: &str,
        rect: [f32; 4],
        size: f32,
        argb: u32,
    ) -> bool {
        let atlas = &self.gui.atlas;
        if !atlas.sprites.contains_key(sprite) {
            return false;
        }
        let [x, y, w, h] = rect;
        let [a, r, g, b] = argb.to_be_bytes();
        horizon_client::ui::tiled(batch, atlas, sprite, x, y, w, h, size, rgba(r, g, b, a));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::BlurRegions;

    #[test]
    fn a_frame_blurs_four_regions_and_the_next_frame_four_again() {
        let regions = BlurRegions::default();
        for _ in 0..2 {
            regions.begin_frame();
            let taken: Vec<bool> = (0..6).map(|_| regions.take()).collect();
            assert_eq!(taken, [true, true, true, true, false, false]);
        }
    }
}
