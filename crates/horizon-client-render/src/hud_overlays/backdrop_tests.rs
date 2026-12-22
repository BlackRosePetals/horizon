use super::*;

/// `GuiGraphicsExtractor.textWithBackdrop`: two pixels around the advance
/// and the nine-pixel font line, independently of glyph-background drawing.
#[test]
fn the_backdrop_frames_the_text_by_two_pixels() {
    let mut out = Vec::new();
    text_with_backdrop(
        &mut out,
        Text::literal("X"),
        10,
        20,
        6,
        u32::MAX,
        0xFF00_0000,
    );
    let Some(GuiDraw::Fill { x0, y0, x1, y1, .. }) = out.first() else {
        panic!("a backdrop is a fill first");
    };
    assert_eq!((*x0, *y0, *x1, *y1), (8, 18, 18, 31));
}
