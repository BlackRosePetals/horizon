//! Presentation values for the vanilla world loading screen.

/// Colors that a native client mod can change on a world-joining, dimension
/// transition or respawn loading screen. Colors are straight-alpha ARGB.
#[derive(Clone, Copy, Debug, PartialEq, Eq, horizon_mod_api_macros::Wire)]
#[non_exhaustive]
pub struct LevelLoadingStyle {
    /// ARGB fill over the stock background before the map, text and bar paint;
    /// alpha blends with it, opaque replaces it. `None` keeps the stock background.
    pub background: Option<u32>,
    /// ARGB color of the progress bar track behind the fill. Defaults to opaque black.
    pub bar_background: u32,
    /// ARGB color of the completed progress bar. Defaults to opaque green.
    pub bar_fill: u32,
}

impl LevelLoadingStyle {
    /// The stock look: the loading reason's background, a black track and a green fill.
    pub const fn new() -> Self {
        Self {
            background: None,
            bar_background: 0xFF00_0000,
            bar_fill: 0xFF00_FF00,
        }
    }
}

impl Default for LevelLoadingStyle {
    fn default() -> Self {
        Self::new()
    }
}
