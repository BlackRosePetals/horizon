//! HUD layers a native mod adds among vanilla's (NeoForge's `RegisterGuiLayersEvent`).

/// A HUD layer a native mod registers once at start: its id and where it goes.
#[derive(Clone, Debug, PartialEq, Eq)]
// exhaustive: a mod builds it with a literal, an id and a placement
#[derive(horizon_mod_api_macros::Wire)]
pub struct GuiLayer {
    /// `<namespace>:<path>` in a namespace other than vanilla's, like `mymod:compass`.
    pub id: String,
    /// Where it goes in the layer order.
    pub placement: GuiLayerPlacement,
}

/// A HUD element a native mod registers once at start (Fabric's `HudElement`): a [`GuiLayer`]
/// that shows only with its parent.
///
/// What the element draws is kept in a frame exactly when its parent drew something in it: not
/// when a mod canceled the parent, the parent had nothing to draw (vehicle health off a mount),
/// or the parent is itself an element that does not show. Its placement says where it is drawn,
/// below or above the parent, and never whether it shows.
#[derive(Clone, Debug, PartialEq, Eq, horizon_mod_api_macros::Wire)]
#[non_exhaustive]
pub struct HudElement {
    /// `<namespace>:<path>` in a namespace other than vanilla's, like `mymod:badge`.
    pub id: String,
    /// Where it goes in the layer order.
    pub placement: GuiLayerPlacement,
    /// The id of the layer it shows with: a vanilla layer, a `GuiLayer`, or another
    /// `HudElement`. An element whose parent is not registered or depends on the element
    /// is logged and left out.
    pub parent: String,
}

impl HudElement {
    /// The element `id`, drawn at `placement` and shown with the layer `parent`.
    pub fn new(
        id: impl Into<String>,
        placement: GuiLayerPlacement,
        parent: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            placement,
            parent: parent.into(),
        }
    }
}

/// Where a mod's HUD layer goes, the four orderings of `RegisterGuiLayersEvent`.
#[derive(Clone, Debug, PartialEq, Eq)]
// exhaustive: NeoForge's four orderings, matched without a wildcard
#[derive(horizon_mod_api_macros::Wire)]
pub enum GuiLayerPlacement {
    /// Below every other layer, the crosshair included (`registerBelowAll`).
    BelowAll,
    /// Right below the layer with this id (`registerBelow`): a vanilla layer, like
    /// `minecraft:hotbar`, or one pushed before this one.
    Below(String),
    /// Right above the layer with this id (`registerAbove`), with the same rule.
    Above(String),
    /// Above every other layer, the tab list included (`registerAboveAll`).
    AboveAll,
}
