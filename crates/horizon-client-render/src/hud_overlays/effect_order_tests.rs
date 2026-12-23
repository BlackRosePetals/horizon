use super::*;

fn icon(sort_order: i32, ambient: bool, duration: i32) -> EffectIcon {
    EffectIcon {
        id: "speed".to_owned(),
        beneficial: true,
        sort_order,
        ambient,
        duration,
        show_icon: true,
    }
}

/// Short effects order by their time left first and the sort order last; two long ones, or two
/// ambient ones, order by the sort order alone.
#[test]
fn both_comparator_branches_use_the_sort_order() {
    assert_eq!(
        compare_effects(&icon(9, false, 100), &icon(1, false, 200)),
        Ordering::Less
    );
    assert_eq!(
        compare_effects(&icon(9, false, 100), &icon(1, false, 100)),
        Ordering::Greater
    );
    assert_eq!(
        compare_effects(&icon(9, false, 40_000), &icon(1, false, 50_000)),
        Ordering::Greater
    );
    assert_eq!(
        compare_effects(&icon(9, true, 100), &icon(1, true, 200)),
        Ordering::Greater
    );
}

/// The HUD lists the highest sort order nearest the corner, and the extremes of `i32` compare
/// without wrapping.
#[test]
fn the_hud_lists_the_highest_sort_order_first() {
    let icons = [
        icon(i32::MIN, false, -1),
        icon(i32::MAX, false, -1),
        icon(0, false, -1),
    ];
    let corners: Vec<(i32, i32)> = effects(200, false, &icons)
        .iter()
        .filter_map(|d| match d {
            GuiDraw::Sprite { sprite, x, y, .. } if sprite == "hud/effect_background" => {
                Some((*x, *y))
            }
            _ => None,
        })
        .collect();
    assert_eq!(corners, [(175, 1), (150, 1), (125, 1)]);
}

/// `Hud.extractPortalOverlay` blits the portal particle sprite it is
/// given (resolved from the pack), not a fixed vanilla name.
#[test]
fn the_portal_overlay_draws_the_sprite_it_is_given() {
    let draw = portal_overlay(20, 10, 1.0, "block/custom_portal");
    assert!(
        matches!(draw, GuiDraw::AtlasSprite { ref sprite, .. } if sprite == "block/custom_portal")
    );
    let overlays = CameraOverlays {
        portal_sprite: "block/custom_portal".to_owned(),
        portal: [1.0, 1.0],
        ..Default::default()
    };
    let mut scope = 0.5;
    let draws = camera_overlays(20, 10, &overlays, &mut scope);
    assert!(draws.iter().any(
        |d| matches!(d, GuiDraw::AtlasSprite { sprite, .. } if sprite == "block/custom_portal")
    ));
}

/// A faded frost keeps its texture at the answered opacity, and a canceled portal does not
/// bring the nausea swirl in its place.
#[test]
fn camera_overlays_follow_the_answers() {
    let overlays = CameraOverlays {
        ticks_frozen: 1,
        percent_frozen: 0.5,
        portal_sprite: "block/nether_portal".to_owned(),
        portal: [1.0, 1.0],
        nausea: 1.0,
        ..Default::default()
    };
    let mut scope = 0.5;
    let draws = camera_overlays_asked(20, 10, &overlays, &mut scope, &mut |overlay, _, a| {
        (overlay == CameraOverlay::PowderSnow).then_some(a / 2.0)
    });
    assert!(matches!(
        draws.as_slice(),
        [GuiDraw::Blit { color, .. }] if *color == white(0.25)
    ));
    let GuiDraw::Fill { color, .. } = faded_spyglass(20, 10, 1.0, 0.5)[1] else {
        panic!("the black below the scope");
    };
    assert_eq!(color >> 24, white(0.5) >> 24);
}
