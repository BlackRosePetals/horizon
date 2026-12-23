use super::*;
use mod_api::DrawContext;

#[derive(Default)]
struct Draw(Vec<([f32; 4], f32, Option<f32>)>);
impl DrawContext for Draw {
    fn blur_region(&mut self, rect: [f32; 4], corner_radius: f32, strength: Option<f32>) -> bool {
        self.0.push((rect, corner_radius, strength));
        strength.is_some()
    }
}

#[test]
fn wire_loopback_a_guest_blur_region_reaches_the_draw_context() {
    mod_api::__private::initialize().unwrap();
    let _phase = mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
    let mut draw = Draw::default();
    let mut cx = Box::new(boundary::Cx::default());
    let mut frame = boundary::Frame::default();
    frame.set_draw_context_mut(&mut draw);
    cx.frames.push(frame);
    let pointer = &mut *cx as *mut boundary::Cx;
    guest::set_transport(Some(Rc::new(move |id, bytes| {
        let mut out = Writer::new();
        // SAFETY: the context and its frame outlive this synchronous transport.
        unsafe { boundary::serve(id, pointer, bytes, &mut out) }.unwrap();
        out.into_bytes()
    })));
    let rect = [1.0, 2.0, 30.0, 40.0];
    assert!(guest::Guest.blur_region(rect, 4.0, Some(8.0)));
    assert!(!guest::Guest.blur_region(rect, 0.0, None));
    guest::set_transport(None);
    drop(cx);
    assert_eq!(draw.0, [(rect, 4.0, Some(8.0)), (rect, 0.0, None)]);
}
