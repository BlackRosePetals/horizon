use super::*;

/// `BossHealthOverlay.extractRenderState` worked by hand: bars at y 12, 31, 50, 69, 88...,
/// each 5 tall, until the next top reaches `guiHeight() / 3`.
#[test]
fn boss_bars_end_where_vanillas_overlay_stops() {
    assert_eq!(boss_bars_bottom(300, 0), 0);
    assert_eq!(boss_bars_bottom(300, 1), 17);
    assert_eq!(boss_bars_bottom(300, 2), 36);
    assert_eq!(boss_bars_bottom(300, 3), 55);
    // A third of 300 is 100: the fifth bar is the last (its next top would be 107).
    assert_eq!(boss_bars_drawn(300, 9), 5);
    assert_eq!(boss_bars_bottom(300, 9), 93);
    // A short view still draws the first.
    assert_eq!(boss_bars_bottom(60, 3), 17);
    // `guiHeight() / 3` is integer division: 152 / 3 = 50 stops at two, 153 / 3 = 51 not.
    assert_eq!(boss_bars_drawn(152, 3), 2);
    assert_eq!(boss_bars_drawn(153, 3), 3);
}

#[test]
fn boss_bars_bottom_is_below_every_drawn_bar() {
    // The missing-glyph metrics: no game assets needed.
    let font = Font::load(
        &horizon_assets::resource_source::ResourceSource::directory(
            "/nonexistent-horizon-hud-test-resources".into(),
        ),
        &std::collections::HashMap::new(),
        &[],
        (1, 1),
        (0, 0),
        crate::hud::Rect {
            u0: 0.0,
            v0: 0.0,
            u1: 1.0,
            v1: 1.0,
            w: 1,
            h: 1,
        },
    );
    let bars: Vec<BossBar> = (0..6)
        .map(|_| BossBar {
            name: Text::literal(""),
            progress: 1.0,
            color: 0,
            overlay: 0,
        })
        .collect();
    for h in [60, 120, 152, 153, 240, 300, 600] {
        let bottom = boss_overlay(400, h, &bars, &font, |_, _| true)
            .iter()
            .filter_map(|d| match d {
                GuiDraw::Sprite { y, h, .. } => Some(y + h),
                _ => None,
            })
            .max();
        assert_eq!(bottom, Some(boss_bars_bottom(h, bars.len())), "height {h}");
    }
}
