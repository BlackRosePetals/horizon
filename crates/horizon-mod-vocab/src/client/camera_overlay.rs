/// One of the overlays `Hud.extractCameraOverlays` draws over the view, asked about in
/// `camera_overlay_pre`. The block, water and fire overlays are [`BlockScreenEffect`]s instead.
///
/// [`BlockScreenEffect`]: crate::BlockScreenEffect
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
#[derive(horizon_mod_api_macros::Wire)]
pub enum CameraOverlay {
    /// The darkening towards the screen's edges, red near the world border.
    Vignette,
    /// A worn item's `camera_overlay` texture, such as the carved pumpkin's blur.
    Equipment,
    /// The frost of standing in powder snow.
    PowderSnow,
    /// The swirl of standing in a nether portal.
    Portal,
    /// The spyglass's scope and the black around it.
    Spyglass,
}
