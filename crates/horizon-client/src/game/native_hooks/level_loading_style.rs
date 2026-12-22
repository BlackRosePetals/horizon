use super::*;
use mod_api::{DimensionTransitionReason, LevelLoadingStyle};

impl Game<'_> {
    /// A world loading screen is about to paint its background, map, text and bar.
    pub(in crate::game) fn native_level_loading_style(
        &self,
        reason: DimensionTransitionReason,
        progress: Option<f32>,
        style: &mut LevelLoadingStyle,
    ) {
        self.fire_level_loading_style(reason, progress, style);
    }
}
