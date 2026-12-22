//! The world loading screen style hook declaration read by the mod API generator.

pub trait Hooks {
    /// Edit `style` before a world-joining, dimension-transition or respawn
    /// loading screen paints its background, map, text and progress bar.
    /// `reason` and `progress` are the values the screen draws; `progress` is
    /// `None` when no progress is shown. The stock map, text and bar paint
    /// after it. A custom screen from `dimension_transition_screen_draw` draws
    /// itself and is not called here. Client only; not on wasm: the loading
    /// screen is a native client service.
    #[hook(side = "client", contract = "listen")]
    fn level_loading_style();
}
