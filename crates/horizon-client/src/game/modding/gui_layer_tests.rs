//! Mod HUD layers in a real game: where `register_gui_layers` puts them among vanilla's layers
//! as the HUD pass draws, and another mod hiding one as it hides a vanilla layer.
use super::{
    execution_role::ExecutionRole,
    mods,
    native_entity_refs::tests::{run_fresh_cases, with_client_game},
};
use horizon_client::hud::HudBatch;
use mod_api::{
    ClientHost, Flow, GuiLayer, GuiLayerDrawEvent, GuiLayerPlacement, GuiLayerPostEvent,
    GuiLayerPreEvent, Hooks, HudElement, ModEntry, RegisterGuiLayersEvent,
    RegisterHudElementsEvent,
};
use std::sync::Mutex;

/// What the HUD pass did, in order: `pre <id>`, `draw <id>`, `post <id>`, and `vanilla <id>`
/// for a vanilla layer's own drawing.
static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn log(entry: String) {
    LOG.lock().unwrap().push(entry);
}

/// Registers its layers around the hotbar and above everything, and draws them.
struct Compass;
#[mod_api::__subscriptions]
impl Hooks for Compass {
    fn register_gui_layers(
        &self,
        _: &mod_api::RegistrationContext,
        event: &mut RegisterGuiLayersEvent<'_>,
    ) {
        use GuiLayerPlacement::*;
        for (id, placement) in [
            (
                "compass:under_crosshair",
                Below("minecraft:crosshair".into()),
            ),
            ("compass:bar", Above("minecraft:hotbar".into())),
            ("compass:top", AboveAll),
        ] {
            event.layers.push(GuiLayer {
                id: id.into(),
                placement,
            });
        }
    }
    fn gui_layer_pre(&self, _: &dyn ClientHost, event: &mut GuiLayerPreEvent<'_>) -> Flow {
        log(format!("pre {}", event.layer));
        Flow::Continue
    }
    fn gui_layer_draw(&self, _: &dyn ClientHost, event: &mut GuiLayerDrawEvent<'_>) {
        if event.layer.starts_with("compass:") {
            log(format!("draw {}", event.layer));
        }
    }
    fn gui_layer_post(&self, _: &dyn ClientHost, event: &mut GuiLayerPostEvent<'_>) {
        log(format!("post {}", event.layer));
    }
}

/// Hides the compass's bar, as it would hide a vanilla layer.
struct Hider;
#[mod_api::__subscriptions]
impl Hooks for Hider {
    fn gui_layer_pre(&self, _: &dyn ClientHost, event: &mut GuiLayerPreEvent<'_>) -> Flow {
        if event.layer == "compass:bar" {
            Flow::Cancel
        } else {
            Flow::Continue
        }
    }
}

/// One vanilla layer through `gui_layer`, as the HUD pass draws it.
fn vanilla(game: &mut super::Game<'_>, batch: &mut HudBatch, id: &'static str) {
    game.gui_layer(id, batch, |_, _| log(format!("vanilla {id}")));
}

fn take() -> Vec<String> {
    std::mem::take(&mut *LOG.lock().unwrap())
}

#[test]
#[ignore = "daily"]
fn mod_layers_draw_in_their_place_and_hide_like_vanilla_layers() {
    // The layer order is kept once per process.
    if run_fresh_cases(
        "game::gui_layer_tests::mod_layers_draw_in_their_place_and_hide_like_vanilla_layers",
        "HORIZON_GUI_LAYER_FIXTURE",
        &["run"],
    ) {
        return;
    }
    with_client_game(|game| {
        mod_platform::__private::install(
            vec![
                ModEntry::new("compass", Box::new(Compass)),
                ModEntry::new("hider", Box::new(Hider)),
            ]
            .into(),
        );
        mods::register_gui_layers(ExecutionRole::Client);
        let mut batch = HudBatch::new([320, 240], game.settings.gui_scale_inputs());

        // A frame where the crosshair is not drawn (third person): the layer under it still
        // draws, before the hotbar. The bar is hidden by the other mod, so it is not drawn,
        // but its `post` still fires, as a vanilla layer's does.
        game.begin_hud_layers(true);
        vanilla(game, &mut batch, "minecraft:hotbar");
        vanilla(game, &mut batch, "minecraft:effects");
        vanilla(game, &mut batch, "minecraft:chat");
        game.end_hud_layers(&mut batch);
        assert_eq!(
            take(),
            [
                "pre compass:under_crosshair",
                "draw compass:under_crosshair",
                "post compass:under_crosshair",
                "pre minecraft:hotbar",
                "vanilla minecraft:hotbar",
                "post minecraft:hotbar",
                "pre compass:bar",
                "post compass:bar",
                "pre minecraft:effects",
                "vanilla minecraft:effects",
                "post minecraft:effects",
                "pre minecraft:chat",
                "vanilla minecraft:chat",
                "post minecraft:chat",
                "pre compass:top",
                "draw compass:top",
                "post compass:top",
            ]
        );

        // With the HUD hidden (F1), vanilla's sleep overlay still draws, and no mod layer.
        game.begin_hud_layers(false);
        vanilla(game, &mut batch, "minecraft:sleep_overlay");
        game.draw_mod_gui_layers(None, &mut batch);
        assert_eq!(
            take(),
            [
                "pre minecraft:sleep_overlay",
                "vanilla minecraft:sleep_overlay",
                "post minecraft:sleep_overlay",
            ]
        );
    });
}

/// Elements with vanilla parents, each drawing one quad at its own x.
struct Badges;
const BADGES: [(&str, Side, &str); 6] = [
    (
        "badges:under",
        Side::Below("minecraft:hotbar"),
        "minecraft:hotbar",
    ),
    (
        "badges:over",
        Side::Above("minecraft:hotbar"),
        "minecraft:hotbar",
    ),
    // On a parent that is drawn after it, itself on the hotbar.
    ("badges:deep", Side::Below("badges:under"), "badges:over"),
    (
        "badges:mount",
        Side::Below("minecraft:chat"),
        "minecraft:vehicle_health",
    ),
    (
        "badges:title",
        Side::Below("minecraft:title"),
        "minecraft:title",
    ),
    (
        "badges:chat",
        Side::Above("minecraft:hotbar"),
        "minecraft:chat",
    ),
];

#[derive(Clone, Copy)]
enum Side {
    Below(&'static str),
    Above(&'static str),
}
#[mod_api::__subscriptions]
impl Hooks for Badges {
    fn register_hud_elements(
        &self,
        _: &mod_api::RegistrationContext,
        event: &mut RegisterHudElementsEvent<'_>,
    ) {
        for (id, side, parent) in BADGES {
            let placement = match side {
                Side::Below(other) => GuiLayerPlacement::Below(other.into()),
                Side::Above(other) => GuiLayerPlacement::Above(other.into()),
            };
            event.elements.push(HudElement::new(id, placement, parent));
        }
    }
    fn gui_layer_pre(&self, _: &dyn ClientHost, event: &mut GuiLayerPreEvent<'_>) -> Flow {
        log(format!("pre {}", event.layer));
        match HIDDEN.lock().unwrap().contains(&event.layer) {
            true => Flow::Cancel,
            false => Flow::Continue,
        }
    }
    fn gui_layer_draw(&self, _: &dyn ClientHost, event: &mut GuiLayerDrawEvent<'_>) {
        if let Some(at) = BADGES.iter().position(|(id, ..)| *id == event.layer) {
            event
                .draw
                .fill([10.0 * at as f32, 0.0, 5.0, 5.0], 0xffff_ffff);
        }
    }
}
/// The layers `Badges` cancels.
static HIDDEN: Mutex<Vec<&str>> = Mutex::new(Vec::new());

/// The x of each quad left after a HUD pass over the vanilla layers `drawn`, in drawing order;
/// vanilla's own are at 100 and up. `minecraft:title` runs and draws nothing.
fn pass(game: &mut super::Game<'_>, hidden: &[&'static str], drawn: &[&'static str]) -> Vec<f32> {
    *HIDDEN.lock().unwrap() = hidden.to_vec();
    let mut batch = HudBatch::new([320, 240], game.settings.gui_scale_inputs());
    game.hud_layers_drawn.next_frame();
    game.begin_hud_layers(true);
    for (n, id) in drawn.iter().enumerate() {
        game.gui_layer(id, &mut batch, |g, batch| {
            if *id != "minecraft:title" {
                batch.fill(&g.gui.atlas, 100.0 + n as f32, 0.0, 5.0, 5.0, u32::MAX);
            }
        });
    }
    game.end_hud_layers(&mut batch);
    game.settle_hud_elements(&mut batch);
    game.hud_layers_drawn.next_frame();
    batch
        .vertices
        .chunks(6)
        .map(|quad| quad[0].pos[0])
        .collect()
}

#[test]
#[ignore = "daily"]
fn an_element_shows_exactly_when_its_parent_draws() {
    // The layer order is kept once per process.
    if run_fresh_cases(
        "game::gui_layer_tests::an_element_shows_exactly_when_its_parent_draws",
        "HORIZON_HUD_ELEMENT_FIXTURE",
        &["run"],
    ) {
        return;
    }
    with_client_game(|game| {
        mod_platform::__private::install(vec![ModEntry::new("badges", Box::new(Badges))].into());
        mods::register_gui_layers(ExecutionRole::Client);
        let all = ["minecraft:hotbar", "minecraft:title", "minecraft:chat"];

        // Off a mount and with no title, those two do not show. The rest are at their places:
        // `deep` and `under` under the hotbar, `chat` and `over` over it.
        assert_eq!(pass(game, &[], &all), [20.0, 0.0, 100.0, 50.0, 10.0, 102.0]);
        // Each hook fired once, at the layer's own place.
        assert_eq!(
            take(),
            [
                "pre badges:deep",
                "pre badges:under",
                "pre minecraft:hotbar",
                "pre badges:chat",
                "pre badges:over",
                "pre badges:title",
                "pre minecraft:title",
                "pre badges:mount",
                "pre minecraft:chat",
            ]
        );
        assert!(game.hud_layer_bounds("badges:under").is_some());
        assert!(game.hud_layer_bounds("badges:mount").is_none());

        // Canceled, or not drawn at all: the same, below and above the parent.
        assert_eq!(pass(game, &["minecraft:hotbar"], &all), [50.0, 102.0]);
        assert_eq!(pass(game, &[], &["minecraft:chat"]), [50.0, 100.0]);
        assert!(game.hud_layer_bounds("badges:under").is_none());
        // `over` canceled takes `deep` with it, though `deep` drew before it.
        assert_eq!(
            pass(game, &["badges:over"], &all),
            [0.0, 100.0, 50.0, 102.0]
        );
        assert_eq!(
            pass(game, &["minecraft:chat"], &all),
            [20.0, 0.0, 100.0, 10.0]
        );
        // The chat screen draws the chat after the HUD pass, over the blurred HUD.
        HIDDEN.lock().unwrap().clear();
        let mut batch = HudBatch::new([320, 240], game.settings.gui_scale_inputs());
        let quad = |batch: &mut HudBatch, g: &super::Game<'_>, x| {
            batch.fill(&g.gui.atlas, x, 0.0, 5.0, 5.0, u32::MAX);
        };
        game.begin_hud_layers(true);
        game.gui_layer("minecraft:hotbar", &mut batch, |g, b| quad(b, g, 100.0));
        game.draw_mod_gui_layers(Some("minecraft:chat"), &mut batch);
        batch.blur_at = batch.vertices.len() as u32;
        game.gui_layer("minecraft:chat", &mut batch, |g, b| quad(b, g, 101.0));
        game.end_hud_layers(&mut batch);
        game.settle_hud_elements(&mut batch);
        let left: Vec<f32> = batch.vertices.chunks(6).map(|q| q[0].pos[0]).collect();
        assert_eq!(left, [20.0, 0.0, 100.0, 50.0, 10.0, 101.0]);
        assert_eq!(batch.blur_at, 5 * 6);
        // The mount draws again.
        assert_eq!(
            pass(game, &[], &["minecraft:vehicle_health", "minecraft:chat"]),
            [50.0, 100.0, 30.0, 101.0]
        );
    });
}

/// Registers a layer right below and right above every vanilla layer.
struct Bracket;
#[mod_api::__subscriptions]
impl Hooks for Bracket {
    fn register_gui_layers(
        &self,
        _: &mod_api::RegistrationContext,
        event: &mut RegisterGuiLayersEvent<'_>,
    ) {
        for vanilla in horizon_client::gui_layers::VANILLA {
            let name = vanilla.trim_start_matches("minecraft:");
            event.layers.push(GuiLayer {
                id: format!("under:{name}"),
                placement: GuiLayerPlacement::Below(vanilla.into()),
            });
            event.layers.push(GuiLayer {
                id: format!("over:{name}"),
                placement: GuiLayerPlacement::Above(vanilla.into()),
            });
        }
    }
    fn gui_layer_pre(&self, _: &dyn ClientHost, event: &mut GuiLayerPreEvent<'_>) -> Flow {
        log(event.layer.to_string());
        Flow::Continue
    }
}

/// The HUD draws vanilla's layers in the order the layer list says, so a layer placed next to any
/// of them draws on that side of it: playing on a mount, as a spectator, and with the chat open.
#[test]
#[ignore = "daily"]
fn the_hud_draws_every_layer_in_the_order_of_the_list() {
    use super::Screen;
    use horizon_client::{command::args::GameMode, gui_layers::VANILLA, mobs::Mob};
    use horizon_core::geometry::Vec3;
    // The layer order is kept once per process.
    if run_fresh_cases(
        "game::gui_layer_tests::the_hud_draws_every_layer_in_the_order_of_the_list",
        "HORIZON_HUD_ORDER_FIXTURE",
        &["run"],
    ) {
        return;
    }
    with_client_game(|game| {
        mod_platform::__private::install(vec![ModEntry::new("bracket", Box::new(Bracket))].into());
        mods::register_gui_layers(ExecutionRole::Client);
        game.title = None;
        game.player =
            Some(horizon_client::motion::PlayerMotion::new(game.motion, Vec3::ZERO).unwrap());
        let pig = game.res.mob_types().get("minecraft:pig").unwrap().clone();
        game.mobs.push(Mob::new(42, pig, Vec3::ZERO, 0.0));
        game.riding = Some(42);

        let mut seen = std::collections::BTreeSet::new();
        for (screen, mode, missing) in [
            (
                Screen::Playing,
                GameMode::Survival,
                &["minecraft:spectator_tooltip"][..],
            ),
            (
                Screen::Playing,
                GameMode::Spectator,
                &[
                    "minecraft:crosshair",
                    "minecraft:vehicle_health",
                    "minecraft:player_health",
                    "minecraft:selected_item_name",
                ],
            ),
            // The chat screen shows no tab list.
            (
                Screen::Chat,
                GameMode::Survival,
                &["minecraft:spectator_tooltip", "minecraft:tab_list"],
            ),
        ] {
            game.screen = screen;
            game.mode = mode;
            take();
            game.hud_layers([320, 240]);
            let drawn = take();
            let listed: Vec<&str> = horizon_client::gui_layers::order()
                .ids()
                .filter(|id| !missing.contains(id))
                .collect();
            assert_eq!(drawn, listed, "{screen:?} {mode:?}");
            seen.extend(drawn);
        }
        // Between them the frames drew every vanilla layer.
        assert!(VANILLA.iter().all(|id| seen.contains(*id)), "{seen:?}");
    });
}
