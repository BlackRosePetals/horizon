use super::*;

impl Game<'_> {
    /// Before one of `Hud.extractCameraOverlays`' overlays is drawn: the mods may fade it through
    /// `alpha` or set `canceled` to leave it out. Client-side.
    pub(in crate::game) fn native_camera_overlay_pre(
        &self,
        call: mod_api::__private::CameraOverlayPreCall<'_>,
    ) {
        self.fire_camera_overlay_pre(call);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::native_entity_refs::tests::with_client_game;
    use horizon_client::{
        hud::HudBatch,
        items::ItemStack,
        motion::PlayerMotion,
        screen_effects::{Blend, ScreenQuad},
    };
    use horizon_core::{geometry::Vec3, nbt::Tag};
    use mod_api::{CameraOverlay, CameraOverlayPreEvent, ClientHost, Flow, Hooks, ModEntry};
    use mod_platform::testing::with_mods;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Copy)]
    enum Answer {
        Keep,
        Fade(f32),
        Cancel,
    }

    #[derive(Default)]
    struct Heard {
        answer: Option<Answer>,
        asked: Vec<(CameraOverlay, String, f32)>,
    }

    struct Overlays(Arc<Mutex<Heard>>);

    #[mod_api::__subscriptions]
    impl Hooks for Overlays {
        fn camera_overlay_pre(
            &self,
            _: &dyn ClientHost,
            event: &mut CameraOverlayPreEvent<'_>,
        ) -> Flow {
            let mut heard = self.0.lock().unwrap();
            heard
                .asked
                .push((event.overlay, event.texture.to_string(), event.alpha));
            match heard.answer.unwrap_or(Answer::Keep) {
                Answer::Keep => Flow::Continue,
                Answer::Fade(alpha) => {
                    event.alpha = alpha;
                    Flow::Continue
                }
                Answer::Cancel => Flow::Cancel,
            }
        }
    }

    /// The vignette, the carved pumpkin's blur and the portal, all at once.
    fn wear_and_stand_in_a_portal(game: &mut Game<'_>) {
        let mut player = PlayerMotion::new(game.motion, Vec3::ZERO).unwrap();
        player.position = Vec3::new(0.5, 64.0, 0.5);
        game.player = Some(player);
        game.screen_fx.portal = 1.0;
        game.screen_fx.o_portal = 1.0;
        let mut stack = ItemStack::new("minecraft:stick", 1);
        stack.data_mut().set_other(
            "minecraft:equippable",
            Some(Tag::compound([
                ("slot", Tag::String("head".into())),
                (
                    "camera_overlay",
                    Tag::String("minecraft:misc/pumpkinblur".into()),
                ),
            ])),
        );
        game.armor[0] = Some(stack);
    }

    /// Each quad's blend and first corner's colour.
    fn colors(quads: &[ScreenQuad]) -> Vec<(Blend, [f32; 4])> {
        quads
            .iter()
            .map(|q| (q.blend, q.vertices[0].color))
            .collect()
    }

    /// A mod hears each camera overlay with its texture, and may fade it or leave it out.
    #[test]
    #[ignore = "daily"]
    fn a_mod_fades_and_hides_camera_overlays() {
        let heard: Arc<Mutex<Heard>> = Arc::default();
        let mods: mod_api::Mods =
            vec![ModEntry::new("overlays", Box::new(Overlays(heard.clone())))].into();
        with_mods(mods, || {
            with_client_game(|game| {
                wear_and_stand_in_a_portal(game);
                let frame = |game: &Game<'_>, answer| {
                    let mut lock = heard.lock().unwrap();
                    lock.answer = Some(answer);
                    lock.asked.clear();
                    drop(lock);
                    colors(&game.screen_quads(0.0, [1000, 500], 1.0, [0.0; 16]))
                };

                let vanilla = frame(game, Answer::Keep);
                assert_eq!(vanilla.len(), 3, "vignette, pumpkin and portal");
                let asked = heard.lock().unwrap().asked.clone();
                let [vignette, pumpkin, portal] = asked.as_slice() else {
                    panic!("{asked:?}");
                };
                assert_eq!(
                    *vignette,
                    (
                        CameraOverlay::Vignette,
                        "minecraft:misc/vignette".to_owned(),
                        1.0
                    )
                );
                assert_eq!(
                    *pumpkin,
                    (
                        CameraOverlay::Equipment,
                        "minecraft:misc/pumpkinblur".to_owned(),
                        1.0
                    )
                );
                assert_eq!((portal.0, portal.2), (CameraOverlay::Portal, 1.0));

                let faded = frame(game, Answer::Fade(0.0));
                assert_eq!(faded.len(), 2, "a black vignette is not drawn at all");
                assert!(faded.iter().all(|(_, color)| color[3] == 0.0));
                assert_eq!(frame(game, Answer::Fade(f32::NAN)), vanilla);
                assert_eq!(frame(game, Answer::Fade(2.0)), vanilla);
                assert!(frame(game, Answer::Cancel).is_empty());
                assert_eq!(heard.lock().unwrap().asked.len(), 3);
            });
        });
    }

    /// The spyglass scope is asked about where the HUD draws it.
    #[test]
    #[ignore = "daily"]
    fn a_mod_hides_the_spyglass_scope() {
        let heard: Arc<Mutex<Heard>> = Arc::default();
        let mods: mod_api::Mods =
            vec![ModEntry::new("overlays", Box::new(Overlays(heard.clone())))].into();
        with_mods(mods, || {
            with_client_game(|game| {
                game.player = Some(PlayerMotion::new(game.motion, Vec3::ZERO).unwrap());
                game.screen = crate::game::Screen::Playing;
                game.inventory[game.selected] = Some(ItemStack::new("minecraft:spyglass", 1));
                assert!(game.hud_reusable());
                game.using = Some((game.selected, 0));
                let draw = |game: &mut Game<'_>, answer| {
                    heard.lock().unwrap().answer = Some(answer);
                    let mut batch = HudBatch::scratch([640, 480]);
                    game.draw_spyglass(&mut batch);
                    batch.vertices.len()
                };
                assert!(!game.hud_reusable(), "the scope is asked about every frame");
                assert!(draw(game, Answer::Keep) > 0);
                assert_eq!(draw(game, Answer::Cancel), 0);
                assert!(
                    heard
                        .lock()
                        .unwrap()
                        .asked
                        .iter()
                        .all(|(overlay, texture, _)| {
                            *overlay == CameraOverlay::Spyglass
                                && texture == "minecraft:misc/spyglass_scope"
                        })
                );
            });
        });
    }
}
