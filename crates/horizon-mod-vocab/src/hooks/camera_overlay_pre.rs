//! The `camera_overlay_pre` hook: declarations the mod API generator reads (see `hooks/mod.rs`).

pub trait Hooks {
    /// Before one of the overlays `Hud.extractCameraOverlays` puts over the view is drawn, once a
    /// frame each: `Vignette`, `Equipment` (a worn item's `camera_overlay`, once for each worn),
    /// `PowderSnow`, `Portal` and `Spyglass`. `texture` is what it draws
    /// (`minecraft:misc/pumpkinblur`; for `Portal`, the portal's sprite). `alpha` comes in as the
    /// opacity the game would draw it with, from 0 to 1: change it to fade the overlay. Set
    /// `canceled` to leave it out. The nausea swirl is not asked about. Not asked while F1 hides
    /// the spyglass, which is drawn with the HUD. Client-side.
    #[notes = r##"## Camera overlays

`camera_overlay_pre(overlay, texture, alpha, canceled)` is asked before each of `Hud.extractCameraOverlays`' overlays: the vignette, a worn item's `camera_overlay` (the carved pumpkin's blur), the powder snow frost, the nether portal and the spyglass scope. Set `canceled` to leave one out, or change `alpha` to fade it. `alpha` starts at what the game would use: 1 for the vignette, a worn item's overlay and the spyglass, the freezing progress for the frost and the eased portal strength for the portal. For the vignette it scales how much the screen is darkened. A value outside 0 to 1 is clamped, and one that is not a number is ignored.

To draw your own scope or blur, cancel vanilla's and draw in a HUD layer registered below `minecraft:crosshair`. The block, water and fire overlays are `extract_block_screen_effect`'s. The nausea swirl is not asked about. With no listener the frame pays one `listened` check for each overlay."##]
    #[hook(
        side = "client",
        contract = "cancel",
        out = "canceled",
        neoforge = "none (vanilla Hud.extractCameraOverlays; Java mods mix into it)",
        cancellable = true
    )]
    fn camera_overlay_pre(
        overlay: mod_api::CameraOverlay,
        texture: &str,
        alpha: &mut f32,
        canceled: &mut bool,
    );
}
