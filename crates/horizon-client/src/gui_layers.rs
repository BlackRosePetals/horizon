//! The HUD's layer order (NeoForge's `GuiLayerManager`): vanilla's layers in the order Horizon
//! draws them, with the layers native mods register (`register_gui_layers`) placed among them
//! once at start, as `RegisterGuiLayersEvent` inserts them. Also which elements show with their
//! parents ([`HudPass`]), and where each layer drew in the last frame ([`LayerBounds`]), for
//! `hud_layer_bounds`.

use crate::hud::HudVertex;
use mod_api::{GuiLayer, GuiLayerPlacement, HudElement, Identifier};
use std::sync::OnceLock;

/// Vanilla's HUD layers in the order Horizon draws them (`VanillaGuiLayers`, without the camera
/// overlays and the debug screen, which the HUD pass does not draw): the ids `gui_layer_pre` fires.
pub const VANILLA: [&str; 16] = [
    "minecraft:crosshair",
    "minecraft:hotbar",
    "minecraft:effects",
    "minecraft:boss_overlay",
    "minecraft:vehicle_health",
    "minecraft:player_health",
    "minecraft:contextual_info_bar",
    "minecraft:selected_item_name",
    "minecraft:spectator_tooltip",
    "minecraft:sleep_overlay",
    "minecraft:overlay_message",
    "minecraft:title",
    "minecraft:scoreboard_sidebar",
    "minecraft:subtitle_overlay",
    "minecraft:chat",
    "minecraft:tab_list",
];

/// The whole layer order: vanilla's layers and the mods'.
#[derive(Debug, PartialEq, Eq)]
pub struct GuiLayers {
    /// Every layer, bottom first: a vanilla id from [`VANILLA`] or a mod's id.
    layers: Vec<String>,
    /// Each element's index in `layers` and its parent's (`register_hud_elements`).
    parents: Vec<(usize, usize)>,
    /// Whether any mod layer is in `layers`.
    mods: bool,
}

/// No mod layers: the HUD draws vanilla's alone, without looking up an order.
static NONE: GuiLayers = GuiLayers {
    layers: Vec::new(),
    parents: Vec::new(),
    mods: false,
};

/// The order with the native mods' layers, kept once at start (`register`).
static ORDER: OnceLock<GuiLayers> = OnceLock::new();

/// Places the layers and elements native mods registered among vanilla's, once at start.
pub fn register(layers: Vec<GuiLayer>, elements: Vec<HudElement>) {
    let order = GuiLayers::place(layers).with_elements(elements);
    if ORDER.set(order).is_err() {
        log::warn!("HUD layers were registered already; these are left out");
    }
}

/// The layer order now: vanilla's alone until the mods' layers are registered.
pub fn order() -> &'static GuiLayers {
    ORDER.get().unwrap_or(&NONE)
}

impl GuiLayers {
    /// `RegisterGuiLayersEvent.register` for each layer in push order: below or above every
    /// layer, or right below or above one already in the list. An id that is not
    /// `<namespace>:<path>` in a mod's namespace, is in the list already, or is placed against
    /// a layer that is not is logged and left out.
    pub fn place(registered: Vec<GuiLayer>) -> Self {
        let mut layers: Vec<String> = VANILLA.iter().map(|&id| id.to_owned()).collect();
        let mut mods = false;
        for GuiLayer { id, placement } in registered {
            let own =
                Identifier::parse_namespaced(&id).is_some_and(|id| id.namespace() != "minecraft");
            let index = |other: &str| layers.iter().position(|layer| layer == other);
            let at = match &placement {
                _ if !own => {
                    log::warn!("HUD layer {id:?} is not <namespace>:<path> in a mod's namespace");
                    continue;
                }
                _ if index(&id).is_some() => {
                    log::warn!("HUD layer {id} is registered twice; the first is kept");
                    continue;
                }
                GuiLayerPlacement::BelowAll => Some(0),
                GuiLayerPlacement::AboveAll => Some(layers.len()),
                GuiLayerPlacement::Below(other) => index(other),
                GuiLayerPlacement::Above(other) => index(other).map(|i| i + 1),
            };
            match at {
                Some(at) => {
                    layers.insert(at, id);
                    mods = true;
                }
                None => log::warn!(
                    "HUD layer {id} is placed against {placement:?}, which is not registered; \
                     it is left out"
                ),
            }
        }
        Self {
            layers,
            parents: Vec::new(),
            mods,
        }
    }

    /// Adds the elements in push order, each once its parent and the layer it is placed against
    /// are in the list, so both may be pushed after it. An element with an id that is taken or
    /// not a mod's, or whose parent or place never comes (it is unknown, or waits for itself), is
    /// logged and left out.
    pub fn with_elements(mut self, elements: Vec<HudElement>) -> Self {
        let mut waiting = elements;
        let mut parents: Vec<(String, String)> = Vec::new();
        loop {
            let before = waiting.len();
            waiting.retain(|element| {
                let HudElement {
                    id,
                    placement,
                    parent,
                    ..
                } = element;
                let own = Identifier::parse_namespaced(id)
                    .is_some_and(|id| id.namespace() != "minecraft");
                if !own || self.position(id).is_some() || self.position(parent).is_none() {
                    return true;
                }
                let at = match placement {
                    GuiLayerPlacement::BelowAll => Some(0),
                    GuiLayerPlacement::AboveAll => Some(self.len()),
                    GuiLayerPlacement::Below(other) => self.position(other),
                    GuiLayerPlacement::Above(other) => self.position(other).map(|i| i + 1),
                };
                let Some(at) = at else { return true };
                self.layers.insert(at, id.clone());
                parents.push((id.clone(), parent.clone()));
                false
            });
            if waiting.len() == before {
                break;
            }
        }
        for element in waiting {
            log::warn!(
                "{element:?} is left out: its id is taken or not <namespace>:<path> in a mod's \
                 namespace, or its parent or the layer it is placed against is not registered"
            );
        }
        self.mods |= !parents.is_empty();
        self.parents = parents
            .iter()
            .filter_map(|(id, parent)| Some((self.position(id)?, self.position(parent)?)))
            .collect();
        self
    }

    /// Whether a mod registered any element.
    pub fn has_elements(&self) -> bool {
        !self.parents.is_empty()
    }

    /// The parent of the element at `index`; `None` for a layer.
    fn parent(&self, index: usize) -> Option<usize> {
        self.parents
            .iter()
            .find_map(|&(at, parent)| (at == index).then_some(parent))
    }

    /// Whether a mod registered any layer.
    pub fn has_mod_layers(&self) -> bool {
        self.mods
    }

    /// How many layers there are, vanilla's and the mods'.
    pub fn len(&self) -> usize {
        self.layers.len()
    }

    /// Whether there are none: the order before the mods' layers are registered.
    pub fn is_empty(&self) -> bool {
        self.layers.is_empty()
    }

    /// Where vanilla layer `id` is in the order.
    pub fn position(&self, id: &str) -> Option<usize> {
        self.layers.iter().position(|layer| layer == id)
    }

    /// The mod layer at `index`; `None` for a vanilla layer or past the end.
    pub fn mod_layer(&self, index: usize) -> Option<&str> {
        self.layers
            .get(index)
            .map(String::as_str)
            .filter(|id| !VANILLA.contains(id))
    }

    /// Every layer's id, bottom first.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.layers.iter().map(String::as_str)
    }
}

/// What drew in one HUD pass, by index in [`GuiLayers`]. An element's parent may draw after it,
/// so what elements drew is taken back at the pass's end where the parent drew nothing.
#[derive(Debug, Default)]
pub struct HudPass {
    drew: Vec<usize>,
    /// Each element's vertices, its pre and post hooks' included, in drawing order.
    elements: Vec<(usize, std::ops::Range<usize>)>,
}

impl HudPass {
    /// Forgets the last pass.
    pub fn begin(&mut self) {
        self.drew.clear();
        self.elements.clear();
    }

    /// The layer at `index` itself drew something.
    pub fn drew(&mut self, index: usize) {
        self.drew.push(index);
    }

    /// The mod layer at `index` and its hooks added `vertices`; kept only for an element.
    pub fn added(&mut self, order: &GuiLayers, index: usize, vertices: std::ops::Range<usize>) {
        if order.parent(index).is_some() {
            self.elements.push((index, vertices));
        }
    }

    /// Whether every layer above `index` in its parent chain drew.
    fn shows(&self, order: &GuiLayers, index: usize) -> bool {
        std::iter::successors(order.parent(index), |&at| order.parent(at))
            .all(|at| self.drew.contains(&at))
    }

    /// The elements that do not show and their vertices, last first, so each range is still right
    /// when the ones before it in this list are gone.
    pub fn hidden<'a>(
        &'a self,
        order: &'a GuiLayers,
    ) -> impl Iterator<Item = (&'a str, std::ops::Range<usize>)> {
        self.elements
            .iter()
            .rev()
            .filter(|(index, _)| !self.shows(order, *index))
            .map(|(index, vertices)| (order.layers[*index].as_str(), vertices.clone()))
    }
}

/// Where each HUD layer drew, measured from the vertices it pushed: the box of what it drew so far
/// this frame, and the box of what it drew in the last frame, which `hud_layer_bounds` reads. A
/// layer keeps its entry once it has drawn, so a frame allocates nothing.
#[derive(Debug, Default)]
pub struct LayerBounds {
    layers: Vec<DrawnLayer>,
    /// A HUD pass ran since the boxes last advanced ([`LayerBounds::begin_hud`]).
    hud_ran: bool,
}

#[derive(Debug)]
struct DrawnLayer {
    id: String,
    /// The corners `[x0, y0, x1, y1]` of what it drew so far this frame.
    drawing: Option<[f32; 4]>,
    /// `[x, y, w, h]` of what it drew in the last frame.
    drawn: Option<[f32; 4]>,
}

impl LayerBounds {
    /// The HUD pass of this frame starts: [`LayerBounds::frame_start`] of the next frame
    /// advances to what it draws.
    pub fn begin_hud(&mut self) {
        self.hud_ran = true;
    }

    /// A frame starts, before anything in it reads a box: when a HUD pass ran since the last
    /// advance, its boxes are what this frame reads. A frame that draws no HUD (a loading frame)
    /// keeps the last HUD pass's boxes, so every read in a frame sees the same last HUD pass.
    pub fn frame_start(&mut self) {
        if std::mem::take(&mut self.hud_ran) {
            self.next_frame();
        }
    }

    /// A frame's HUD starts: what the layers drew in the frame before is what is read now, and a
    /// layer that drew nothing there, or nothing with an area, reads none.
    pub fn next_frame(&mut self) {
        for layer in &mut self.layers {
            layer.drawn = layer
                .drawing
                .take()
                .filter(|[x0, y0, x1, y1]| x1 > x0 && y1 > y0)
                .map(|[x0, y0, x1, y1]| [x0, y0, x1 - x0, y1 - y0]);
        }
    }

    /// Layer `id` drew `vertices` this frame: the batch's vertices its drawing pushed, in GUI
    /// pixels with its pose and clip applied. A layer drawn twice in a frame covers both; a vertex
    /// that is not finite is passed over.
    pub fn record(&mut self, id: &str, vertices: &[HudVertex]) {
        let drew = vertices
            .iter()
            .map(|v| v.pos)
            .filter(|[x, y]| x.is_finite() && y.is_finite())
            .fold(None, |corners, [x, y]| Some(grow(corners, [x, y, x, y])));
        let Some(drew) = drew else {
            return;
        };
        let at = match self.layers.iter().position(|layer| layer.id == id) {
            Some(at) => at,
            None => {
                self.layers.push(DrawnLayer {
                    id: id.to_owned(),
                    drawing: None,
                    drawn: None,
                });
                self.layers.len() - 1
            }
        };
        let drawing = &mut self.layers[at].drawing;
        *drawing = Some(grow(*drawing, drew));
    }

    /// What layer `id` drew this frame was taken back.
    pub fn forget(&mut self, id: &str) {
        if let Some(layer) = self.layers.iter_mut().find(|layer| layer.id == id) {
            layer.drawing = None;
        }
    }

    /// `[x, y, w, h]` in GUI pixels of what layer `id` drew in the last frame; none when it drew
    /// nothing there.
    pub fn get(&self, id: &str) -> Option<[f32; 4]> {
        self.layers.iter().find(|layer| layer.id == id)?.drawn
    }
}

/// `corners` grown to hold the corners `[x0, y0, x1, y1]`.
fn grow(corners: Option<[f32; 4]>, [x0, y0, x1, y1]: [f32; 4]) -> [f32; 4] {
    match corners {
        Some([a0, b0, a1, b1]) => [a0.min(x0), b0.min(y0), a1.max(x1), b1.max(y1)],
        None => [x0, y0, x1, y1],
    }
}

#[cfg(test)]
#[path = "gui_layer_bounds_tests.rs"]
mod bounds_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(id: &str, placement: GuiLayerPlacement) -> GuiLayer {
        GuiLayer {
            id: id.into(),
            placement,
        }
    }

    fn element(id: &str, placement: GuiLayerPlacement, parent: &str) -> HudElement {
        HudElement::new(id, placement, parent)
    }

    fn mods(order: &GuiLayers) -> Vec<&str> {
        order.ids().filter(|id| !VANILLA.contains(id)).collect()
    }

    /// The order around each mod layer: the layer under it and the one over it.
    fn around<'a>(order: &'a GuiLayers, id: &str) -> (Option<&'a str>, Option<&'a str>) {
        let ids: Vec<&str> = order.ids().collect();
        let at = ids.iter().position(|layer| *layer == id).unwrap();
        (
            at.checked_sub(1).map(|below| ids[below]),
            ids.get(at + 1).copied(),
        )
    }

    #[test]
    fn layers_go_where_register_gui_layers_event_inserts_them() {
        use GuiLayerPlacement::*;
        let order = GuiLayers::place(vec![
            layer("compass:bar", Above("minecraft:hotbar".into())),
            // Below the compass, so between the hotbar and it.
            layer("compass:shadow", Below("compass:bar".into())),
            layer("compass:first", BelowAll),
            layer("compass:last", AboveAll),
            // A second `BelowAll` goes under the first.
            layer("compass:very_first", BelowAll),
            layer("compass:over_chat", Above("minecraft:chat".into())),
        ]);
        assert!(order.has_mod_layers());
        assert_eq!(order.len(), VANILLA.len() + 6);
        assert_eq!(
            around(&order, "compass:shadow"),
            (Some("minecraft:hotbar"), Some("compass:bar"))
        );
        assert_eq!(
            around(&order, "compass:bar"),
            (Some("compass:shadow"), Some("minecraft:effects"))
        );
        assert_eq!(
            around(&order, "compass:very_first"),
            (None, Some("compass:first"))
        );
        assert_eq!(
            around(&order, "compass:first"),
            (Some("compass:very_first"), Some("minecraft:crosshair"))
        );
        assert_eq!(
            around(&order, "compass:over_chat"),
            (Some("minecraft:chat"), Some("minecraft:tab_list"))
        );
        assert_eq!(
            around(&order, "compass:last"),
            (Some("minecraft:tab_list"), None)
        );
        // Vanilla's own order is unchanged around them.
        let vanilla: Vec<&str> = order.ids().filter(|id| VANILLA.contains(id)).collect();
        assert_eq!(vanilla, VANILLA);
        assert_eq!(order.mod_layer(0), Some("compass:very_first"));
        assert_eq!(order.mod_layer(2), None, "the crosshair is vanilla's");
        assert_eq!(order.position("minecraft:crosshair"), Some(2));
    }

    #[test]
    fn a_layer_that_cannot_be_placed_is_left_out() {
        use GuiLayerPlacement::*;
        let order = GuiLayers::place(vec![
            layer("minecraft:hotbar", AboveAll),
            layer("minecraft:mine", AboveAll),
            layer("no_namespace", AboveAll),
            layer("compass:bar", AboveAll),
            layer("compass:bar", BelowAll),
            // Against a layer pushed later: not in the list yet.
            layer("compass:early", Below("compass:late".into())),
            layer("compass:late", AboveAll),
            layer("compass:lost", Above("minecraft:no_such_layer".into())),
        ]);
        let mods: Vec<&str> = order.ids().filter(|id| !VANILLA.contains(id)).collect();
        assert_eq!(mods, ["compass:bar", "compass:late"]);
        assert_eq!(
            order.position("compass:bar"),
            Some(VANILLA.len()),
            "the first registration of an id is kept"
        );
    }

    #[test]
    fn no_registration_leaves_vanilla_alone() {
        let order = GuiLayers::place(Vec::new());
        assert!(!order.has_mod_layers());
        assert!(order.ids().eq(VANILLA));
        assert!(order.mod_layer(0).is_none());
        assert!(!NONE.has_mod_layers() && NONE.is_empty());
    }

    #[test]
    fn elements_wait_for_a_parent_and_place_pushed_after_them() {
        use GuiLayerPlacement::*;
        let order = GuiLayers::place(vec![layer("compass:bar", Above("minecraft:hotbar".into()))])
            .with_elements(vec![
                element("compass:badge", Below("compass:top".into()), "compass:top"),
                element("compass:top", Above("compass:bar".into()), "compass:bar"),
            ]);
        assert_eq!(
            around(&order, "compass:badge"),
            (Some("compass:bar"), Some("compass:top"))
        );
        assert_eq!(
            around(&order, "compass:top"),
            (Some("compass:badge"), Some("minecraft:effects"))
        );
    }

    #[test]
    fn elements_with_a_bad_id_parent_or_place_are_left_out() {
        use GuiLayerPlacement::*;
        let order = GuiLayers::place(Vec::new()).with_elements(vec![
            element("compass:fine", AboveAll, "minecraft:hotbar"),
            element("compass:fine", BelowAll, "minecraft:hotbar"),
            element("minecraft:badge", AboveAll, "minecraft:hotbar"),
            element("no_namespace", AboveAll, "minecraft:hotbar"),
            element("compass:orphan", AboveAll, "compass:nowhere"),
            element(
                "compass:lost",
                Above("compass:nowhere".into()),
                "minecraft:hotbar",
            ),
            element("compass:itself", AboveAll, "compass:itself"),
            element("compass:a", AboveAll, "compass:b"),
            element("compass:b", AboveAll, "compass:a"),
            element("compass:under_a", AboveAll, "compass:a"),
        ]);
        assert_eq!(mods(&order), ["compass:fine"]);
        assert_eq!(order.position("compass:fine"), Some(VANILLA.len()));
        let none = GuiLayers::place(Vec::new()).with_elements(vec![element(
            "compass:a",
            AboveAll,
            "compass:a",
        )]);
        assert!(!none.has_mod_layers() && !none.has_elements());
    }
}
