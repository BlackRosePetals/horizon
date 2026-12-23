//! Moving the focus with a controller's D-pad (`gamepad.rs`), by where controls are on screen
//! rather than in Tab's order, and pressing what has it.
//!
//! Every control [`crate::keyboard`] makes reachable, and every text field, carries a [`Mark`]:
//! an empty element over it that, on a frame the D-pad asks for, writes down where the control
//! is, the part of it its scroll area shows, and a focus handle of its own that tells whether the
//! control has the focus (the focused element contains it). A move picks the nearest control
//! that way ([`pick`]) among those a pointer could reach there: a dialog's blocking backdrop
//! hides the page's controls under it. A control outside its list's view moves into it the way
//! the wheel scrolls it.
//!
//! The marks are read from a frame drawn whole, on the frame after the press: a frame drawn
//! again from the last one keeps places from before a scroll.

use gpui::{
    point, px, AnyElement, App, Bounds, Edges, Element, ElementId, FocusHandle, GlobalElementId,
    Hitbox, HitboxBehavior, InspectorElementId, IntoElement, KeyDownEvent, KeyUpEvent, Keystroke,
    LayoutId, Length, MouseMoveEvent, Pixels, PlatformInput, Point, Position, ScrollDelta,
    ScrollEvent, ScrollSource, Style, TouchPhase, Window, WindowId,
};
use std::cell::{Cell, RefCell};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dir {
    Up,
    Down,
    Left,
    Right,
}

/// What a mark stands for.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    /// A control pressed with Enter.
    Control,
    /// The control the focus starts on when nothing has it: Play.
    Home,
}

/// An empty element over a control that tells the D-pad where it is (see the module's doc).
pub(crate) struct Mark {
    kind: Kind,
    /// A text field's own focus handle: the D-pad focuses it directly, and A on it opens Steam's
    /// keyboard on a Steam Deck.
    field: Option<FocusHandle>,
}

/// The mark of a control [`crate::keyboard`] makes reachable.
pub(crate) fn mark(kind: Kind) -> Mark {
    Mark { kind, field: None }
}

/// The mark of a text field whose box tracks `focus`.
pub(crate) fn field(focus: &FocusHandle) -> Mark {
    Mark {
        kind: Kind::Control,
        field: Some(focus.clone()),
    }
}

/// A mark as the frame drew it.
#[derive(Clone)]
struct Drawn {
    window: WindowId,
    kind: Kind,
    field: Option<FocusHandle>,
    mark: FocusHandle,
    hitbox: Hitbox,
    bounds: Bounds<Pixels>,
    /// The part of the window its scroll areas and plates let it show in.
    clip: Bounds<Pixels>,
    /// Enclosing scroll viewports recorded at paint time (scope id, bounds), outermost first,
    /// before inner cuts.
    viewports: Vec<(u64, Bounds<Pixels>)>,
}

impl Drawn {
    /// The part of the control on screen, if any.
    fn visible(&self) -> Option<Bounds<Pixels>> {
        let v = self.bounds.intersect(&self.clip);
        (v.size.width > px(2.) && v.size.height > px(2.)).then_some(v)
    }

    /// Whether a pointer could reach the control: on screen, and not under a dialog's backdrop
    /// or anything else that blocks the pointer.
    fn reachable(&self, window: &Window) -> bool {
        self.visible()
            .is_some_and(|v| self.hitbox.is_hovered_at(v.center(), window))
    }
}

/// What a press waits a whole frame for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Want {
    Move(Dir),
    /// A: press the focused control, or focus Play when nothing has the focus.
    Activate,
    /// Tab: scroll the newly focused control into its list's view.
    Reveal,
    /// D-pad follow-up: reveal through enclosing scroll areas and move the pointer with focus,
    /// if Tab navigation has not happened since this generation.
    RevealPad(u64),
}

thread_local! {
    /// The marks of the frame drawn for the press waiting, while one waits.
    static DRAWN: RefCell<Vec<Drawn>> = const { RefCell::new(Vec::new()) };
    /// Whether marks write themselves down: only on the frame a press waits for.
    static RECORDING: Cell<bool> = const { Cell::new(false) };
    /// A press waits for its frame, and the one that came meanwhile (later ones replace it).
    static WAITING: Cell<bool> = const { Cell::new(false) };
    static QUEUED: Cell<Option<Want>> = const { Cell::new(None) };
    /// A reveal follow-up requested by an internal focus scroll, kept apart from user input.
    /// Holds the Tab generation when the pointer follow was requested.
    static REVEAL_AFTER: Cell<Option<u64>> = const { Cell::new(None) };
    /// Advanced by Tab/Shift+Tab and mouse input so a pending controller pointer-follow does not
    /// move the pointer after another input took over.
    static TAB_GEN: Cell<u64> = const { Cell::new(0) };
    /// A Tab reveal requested while another request waits for its frame, kept apart from
    /// controller input so it cannot replace a queued activation or move.
    static TAB_REVEAL: Cell<bool> = const { Cell::new(false) };
    /// Where the focus was put last, the right stick's point.
    static FOCUS_AT: Cell<Option<Point<Pixels>>> = const { Cell::new(None) };
    /// Scroll viewports being painted (scope id, bounds), innermost last.
    static VIEWPORT_STACK: RefCell<Vec<(u64, Bounds<Pixels>)>> = const { RefCell::new(Vec::new()) };
    /// Every scroll viewport painted on the recorded frame, with its window and parent scope.
    static FRAME_VIEWPORTS: RefCell<Vec<FrameViewport>> = const { RefCell::new(Vec::new()) };
    static NEXT_VIEWPORT_ID: Cell<u64> = const { Cell::new(0) };
}

#[derive(Clone, Copy)]
struct FrameViewport {
    window: WindowId,
    id: u64,
    parent: Option<u64>,
    bounds: Bounds<Pixels>,
}

/// Wraps a scroll container, recording its bounds as the viewport for the marks painted inside
/// it. Inner cuts and plates can then clip a mark to an empty rectangle, while the recorded
/// viewport still tells [`reveal`] where its list shows.
pub(crate) struct ViewportScope {
    child: Option<AnyElement>,
    left: Pixels,
    right: Pixels,
    top: Pixels,
    bottom: Pixels,
}

pub(crate) fn viewport_scope(child: impl IntoElement) -> ViewportScope {
    viewport_scope_inset(child, px(0.), px(0.), px(0.), px(0.))
}

/// Like [`viewport_scope`], with the viewport shrunk by overlays on its edges (such as the
/// nav strip's scroll arrows).
pub(crate) fn viewport_scope_inset(
    child: impl IntoElement,
    left: Pixels,
    right: Pixels,
    top: Pixels,
    bottom: Pixels,
) -> ViewportScope {
    ViewportScope {
        child: Some(child.into_any_element()),
        left,
        right,
        top,
        bottom,
    }
}

impl IntoElement for ViewportScope {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for ViewportScope {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let layout = self
            .child
            .as_mut()
            .expect("ViewportScope::request_layout called once")
            .request_layout(window, cx);
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let viewport = Bounds::new(
            point(bounds.left() + self.left, bounds.top() + self.top),
            gpui::size(
                (bounds.size.width - self.left - self.right).max(px(0.)),
                (bounds.size.height - self.top - self.bottom).max(px(0.)),
            ),
        );
        let id = NEXT_VIEWPORT_ID.get();
        NEXT_VIEWPORT_ID.set(id.wrapping_add(1));
        let parent = VIEWPORT_STACK.with_borrow(|stack| stack.last().map(|(id, _)| *id));
        VIEWPORT_STACK.with_borrow_mut(|stack| stack.push((id, viewport)));
        if RECORDING.get() {
            FRAME_VIEWPORTS.with_borrow_mut(|all| {
                all.push(FrameViewport {
                    window: window.window_handle().window_id(),
                    id,
                    parent,
                    bounds: viewport,
                });
            });
        }
        if let Some(child) = &mut self.child {
            child.prepaint(window, cx);
        }
        VIEWPORT_STACK.with_borrow_mut(|stack| {
            stack.pop();
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(child) = &mut self.child {
            child.paint(window, cx);
        }
    }
}

/// Asks for `want` on the next frame drawn whole.
pub(crate) fn ask(want: Want, window: &mut Window) {
    ask_with(want, scroll_passes(want), window);
}

/// How many times a request may scroll a list and run again on the next recorded frame.
/// Reveal steps through nested scroll areas; a D-pad move may scroll its list on by once at
/// the end.
fn scroll_passes(want: Want) -> u8 {
    match want {
        Want::Reveal | Want::RevealPad(_) => 4,
        Want::Move(_) => 1,
        Want::Activate => 0,
    }
}

/// Moves the keyboard focus with Tab or Shift+Tab, then scrolls the newly focused control into
/// its list's view after the next frame records the marks.
pub(crate) fn tab(shift: bool, window: &mut Window, cx: &mut App) {
    TAB_GEN.set(TAB_GEN.get().wrapping_add(1));
    REVEAL_AFTER.set(None);
    if shift {
        window.focus_prev(cx);
    } else {
        window.focus_next(cx);
    }
    if WAITING.get() {
        TAB_REVEAL.set(true);
    } else {
        ask(Want::Reveal, window);
    }
}

/// Stops a pending controller focus follow-up from moving the pointer after mouse input.
pub(crate) fn cancel_pointer_follow() {
    TAB_GEN.set(TAB_GEN.get().wrapping_add(1));
}

fn ask_with(want: Want, passes_left: u8, window: &mut Window) {
    if WAITING.get() {
        QUEUED.set(Some(want));
        return;
    }
    WAITING.set(true);
    DRAWN.with_borrow_mut(Vec::clear);
    FRAME_VIEWPORTS.with_borrow_mut(Vec::clear);
    NEXT_VIEWPORT_ID.set(0);
    RECORDING.set(true);
    window.refresh();
    // Next-frame callbacks run before that frame is drawn: the second one runs after it.
    window.on_next_frame(move |window, _| {
        window.on_next_frame(move |window, cx| {
            RECORDING.set(false);
            let drawn = DRAWN.take();
            let id = window.window_handle().window_id();
            let drawn: Vec<Drawn> = drawn.into_iter().filter(|d| d.window == id).collect();
            let again = answer(want, passes_left, &drawn, window, cx);
            WAITING.set(false);
            let queued = QUEUED.take();
            let reveal_after = REVEAL_AFTER.take();
            let tab_reveal = TAB_REVEAL.take();
            match (again, queued) {
                (_, Some(next)) => {
                    if let Some(gen) = reveal_after {
                        REVEAL_AFTER.set(Some(gen));
                    }
                    if tab_reveal {
                        TAB_REVEAL.set(true);
                    }
                    ask_with(next, scroll_passes(next), window);
                }
                (true, None) => {
                    if let Some(gen) = reveal_after {
                        REVEAL_AFTER.set(Some(gen));
                    }
                    if tab_reveal {
                        TAB_REVEAL.set(true);
                    }
                    ask_with(want, passes_left.saturating_sub(1), window);
                }
                (false, None) => {
                    if let Some(gen) = reveal_after {
                        let want = if gen == TAB_GEN.get() {
                            Want::RevealPad(gen)
                        } else {
                            Want::Reveal
                        };
                        ask_with(want, scroll_passes(want), window);
                    } else if tab_reveal {
                        ask_with(Want::Reveal, scroll_passes(Want::Reveal), window);
                    }
                }
            }
        });
    });
}

/// Does `want` with the marks a whole frame drew. True to ask once more after a scroll that
/// may bring the next control into the list.
fn answer(want: Want, passes_left: u8, drawn: &[Drawn], window: &mut Window, cx: &mut App) -> bool {
    let focused = window.focused(cx);
    let current = focused
        .as_ref()
        .and_then(|f| focused_mark(f, drawn, window));
    let Some(c) = current else {
        if !matches!(want, Want::Reveal | Want::RevealPad(_)) {
            if let Some(home) = start(drawn, window) {
                focus(home, drawn, window, cx);
            }
        }
        return false;
    };
    match want {
        Want::Reveal => {
            let (scrolled, _) = reveal(&drawn[c], drawn, window, cx);
            passes_left > 0 && scrolled
        }
        Want::RevealPad(gen) => {
            let (scrolled, after) = reveal(&drawn[c], drawn, window, cx);
            if gen == TAB_GEN.get() {
                move_pointer(after, window, cx);
            }
            passes_left > 0 && scrolled
        }
        Want::Activate => {
            if drawn[c].field.is_some() {
                steam_keyboard();
            } else {
                key("enter", window, cx);
            }
            false
        }
        Want::Move(dir) => {
            let here = &drawn[c];
            let here_reachable = here.reachable(window);
            let candidates: Vec<(usize, Bounds<Pixels>)> = (drawn.iter().enumerate())
                .filter(|&(i, d)| {
                    // In view, or out of view further along the same list (one in view that a
                    // pointer can't reach is under something).
                    i != c
                        && (d.reachable(window)
                            || (here_reachable && d.clip == here.clip && d.visible().is_none()))
                })
                .map(|(i, d)| (i, d.bounds))
                .collect();
            // The nearest that takes the focus: a disabled button doesn't.
            let ranked = pick(here.bounds, &candidates, dir);
            if ranked.iter().any(|&next| focus(next, drawn, window, cx)) {
                false
            } else if passes_left > 0 && here.clip.size.height < window.viewport_size().height {
                // The list's end in view holds nothing further: scroll it on by most of a view,
                // and look again (a long list draws only the rows near its view).
                let by = match dir {
                    Dir::Up => point(px(0.), here.clip.size.height * 0.6),
                    Dir::Down => point(px(0.), -here.clip.size.height * 0.6),
                    Dir::Left => point(here.clip.size.width * 0.6, px(0.)),
                    Dir::Right => point(-here.clip.size.width * 0.6, px(0.)),
                };
                let at = here.visible().map_or(here.clip.center(), |v| v.center());
                wheel(at, by, window, cx);
                true
            } else {
                false
            }
        }
    }
}

/// The mark of the control that has the focus `f`: the field it is, or the one control it
/// contains (with any controls inside that one). None when `f` is a page or the window.
fn focused_mark(f: &FocusHandle, drawn: &[Drawn], window: &Window) -> Option<usize> {
    if let Some(i) = drawn.iter().position(|d| d.field.as_ref() == Some(f)) {
        return Some(i);
    }
    let inside: Vec<usize> = (0..drawn.len())
        .filter(|&i| f.contains(&drawn[i].mark, window))
        .collect();
    let outer = *inside.iter().max_by(|&&a, &&b| {
        area(drawn[a].bounds)
            .partial_cmp(&area(drawn[b].bounds))
            .unwrap_or(std::cmp::Ordering::Equal)
    })?;
    inside
        .iter()
        .all(|&i| nested(drawn[i].bounds, drawn[outer].bounds))
        .then_some(outer)
}

/// Where the focus starts: Play when it can be reached, else the reachable control nearest the
/// top left.
fn start(drawn: &[Drawn], window: &Window) -> Option<usize> {
    let reachable: Vec<usize> = (0..drawn.len())
        .filter(|&i| drawn[i].reachable(window))
        .collect();
    reachable
        .iter()
        .copied()
        .find(|&i| drawn[i].kind == Kind::Home)
        .or_else(|| {
            reachable.iter().copied().min_by(|&a, &b| {
                let (a, b) = (drawn[a].bounds.origin, drawn[b].bounds.origin);
                (a.y, a.x)
                    .partial_cmp(&(b.y, b.x))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
        })
}

/// Focuses the control of mark `i` and scrolls it into its list's view. False when it can't
/// take the focus.
fn focus(i: usize, drawn: &[Drawn], window: &mut Window, cx: &mut App) -> bool {
    let target = &drawn[i];
    let focused = if let Some(field) = &target.field {
        window.focus(field, cx);
        true
    } else {
        focus_control(target, drawn, window, cx)
    };
    if focused {
        // The pointer follows: a row shows the buttons it shows under the pointer, and a tooltip
        // says what an icon does.
        let (scrolled, at) = reveal(target, drawn, window, cx);
        move_pointer(at, window, cx);
        // A controller move that scrolled an inner list may still be clipped by an enclosing
        // scroll area; request a reveal pass on the next recorded frame without touching any
        // controller input that arrived meanwhile.
        if scrolled {
            if WAITING.get() {
                REVEAL_AFTER.set(Some(TAB_GEN.get()));
            } else {
                ask(Want::RevealPad(TAB_GEN.get()), window);
            }
        }
    }
    focused
}

/// Focuses the control `target` marks. GPUI keeps a control's focus handle to itself, so this
/// walks Tab's order for the handle that contains the mark and no control outside it, and puts
/// the focus back where it was when there is none.
fn focus_control(target: &Drawn, drawn: &[Drawn], window: &mut Window, cx: &mut App) -> bool {
    let before = window.focused(cx);
    let mut first: Option<FocusHandle> = None;
    // More than any page has, should Tab's order not come round.
    for _ in 0..2000 {
        window.focus_next(cx);
        let Some(h) = window.focused(cx) else {
            break;
        };
        if first.as_ref() == Some(&h) {
            break;
        }
        first.get_or_insert_with(|| h.clone());
        if h.contains(&target.mark, window)
            && drawn
                .iter()
                .all(|d| nested(d.bounds, target.bounds) || !h.contains(&d.mark, window))
        {
            return true;
        }
    }
    match before {
        Some(h) => window.focus(&h, cx),
        None => window.blur(cx),
    }
    false
}

/// Moves the pointer to `at`, as the D-pad does to follow the focus.
fn move_pointer(at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    window.dispatch_event(
        PlatformInput::MouseMove(MouseMoveEvent {
            position: at,
            pressed_button: None,
            modifiers: window.modifiers(),
        }),
        cx,
    );
}

/// Whether `clip` is large enough for clamping a point inside it.
fn usable_clip(clip: Bounds<Pixels>) -> bool {
    clip.size.width > px(2.) && clip.size.height > px(2.)
}

/// The scroll viewport that shows `d`, for its scroll math and synthetic wheel point. The
/// viewport recorded at paint time is used even when an inner cut leaves the clip empty or
/// partial. Marks painted outside a [`ViewportScope`] fall back to their usable clip, or borrow
/// another mark's clip in the same column, excluding fixed bars whose root clip covers the whole
/// window.
fn reveal_clip(d: &Drawn, drawn: &[Drawn], window: &Window) -> Bounds<Pixels> {
    if let Some((_, viewport)) = d
        .viewports
        .iter()
        .rev()
        .copied()
        .find(|(_, v)| usable_clip(*v))
    {
        return viewport;
    }
    if usable_clip(d.clip) {
        return d.clip;
    }
    let window_clip = Bounds::new(point(px(0.), px(0.)), window.viewport_size());
    let center_x = d.bounds.center().x;
    let candidates: Vec<&Drawn> = drawn
        .iter()
        .filter(|m| m.window == d.window && usable_clip(m.clip))
        .filter(|m| m.clip.left() <= center_x && center_x <= m.clip.right())
        .filter(|m| {
            m.clip.size.width < window_clip.size.width
                || m.clip.size.height < window_clip.size.height
        })
        .collect();
    let fits = candidates
        .iter()
        .copied()
        .filter(|m| {
            m.clip.size.width >= d.bounds.size.width && m.clip.size.height >= d.bounds.size.height
        })
        .min_by(|a, b| gap(a.clip, d.bounds).total_cmp(&gap(b.clip, d.bounds)));
    if let Some(m) = fits {
        return m.clip;
    }
    candidates
        .into_iter()
        .max_by(|a, b| {
            area(a.clip)
                .partial_cmp(&area(b.clip))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map_or(window_clip, |m| m.clip)
}

fn gap(a: Bounds<Pixels>, b: Bounds<Pixels>) -> f32 {
    let dx = f32::from(a.left().max(b.left()) - a.right().min(b.right())).max(0.);
    let dy = f32::from(a.top().max(b.top()) - a.bottom().min(b.bottom())).max(0.);
    dx * dx + dy * dy
}

/// Scrolls the control's list so all of it shows, with a little room, as the wheel would. With
/// nested scroll areas, the outermost one that clips the control scrolls this pass; the caller
/// asks again on the next frame so the next container sees the moved control. True when a wheel
/// step was sent.
fn reveal(d: &Drawn, drawn: &[Drawn], window: &mut Window, cx: &mut App) -> (bool, Point<Pixels>) {
    // Where the control is, or will be once the scroll areas inside the next one have scrolled.
    let mut b = d.bounds;
    let mut views: Vec<Bounds<Pixels>> = Vec::new();
    let mut view_ids: Vec<Option<u64>> = Vec::new();
    for (id, view) in d.viewports.iter().copied() {
        if usable_clip(view) {
            views.push(view);
            view_ids.push(Some(id));
        }
    }
    if views.is_empty() {
        views.push(reveal_clip(d, drawn, window));
        view_ids.push(None);
    }
    let frame: Vec<FrameViewport> = FRAME_VIEWPORTS.with_borrow(|all| {
        all.iter()
            .filter(|scope| scope.window == d.window)
            .copied()
            .collect()
    });
    let mut scrolled = false;
    let mut deeper_shift = Point::default();
    let mut center = d.bounds.center();
    for (i, view) in views.iter().enumerate().rev() {
        let by = point(
            along(b.left(), b.right(), view.left(), view.right()),
            along(b.top(), b.bottom(), view.top(), view.bottom()),
        );
        if by == Point::default() {
            continue;
        }
        // The visible part of this viewport, and a wheel point clear of every nested or sibling
        // viewport so the event reaches this container instead of scrolling one inside it.
        let mut area = *view;
        for outer in &views[..i] {
            area = area.intersect(outer);
        }
        if !usable_clip(area) {
            // This list is out of sight: bring the place its control will have into view.
            b.origin += by;
            continue;
        }
        let target = view_ids[i];
        let mut descendants: Vec<u64> = Vec::new();
        if let Some(target) = target {
            descendants.push(target);
            loop {
                let before = descendants.len();
                for scope in &frame {
                    if let Some(parent) = scope.parent {
                        if descendants.contains(&parent) && !descendants.contains(&scope.id) {
                            descendants.push(scope.id);
                        }
                    }
                }
                if descendants.len() == before {
                    break;
                }
            }
        }
        let blockers: Vec<Bounds<Pixels>> = frame
            .iter()
            .filter(|scope| Some(scope.id) != target && descendants.contains(&scope.id))
            .map(|scope| scope.bounds)
            .collect();
        let at = wheel_point(area, &blockers, d.bounds.center());
        wheel(at, by, window, cx);
        center = point(center.x + by.x, center.y + by.y);
        if i + 1 < views.len() {
            deeper_shift = by;
        }
        scrolled = true;
        break;
    }
    let innermost = views
        .last()
        .copied()
        .unwrap_or_else(|| reveal_clip(d, drawn, window));
    let innermost = Bounds::new(
        point(
            innermost.origin.x + deeper_shift.x,
            innermost.origin.y + deeper_shift.y,
        ),
        innermost.size,
    );
    let after = point(
        center
            .x
            .clamp(innermost.left() + px(1.), innermost.right() - px(1.)),
        center
            .y
            .clamp(innermost.top() + px(1.), innermost.bottom() - px(1.)),
    );
    FOCUS_AT.set(Some(after));
    (scrolled, after)
}

/// A wheel point inside `area` that no nested or sibling viewport covers, preferring the
/// control's middle.
fn wheel_point(
    area: Bounds<Pixels>,
    blockers: &[Bounds<Pixels>],
    prefer: Point<Pixels>,
) -> Point<Pixels> {
    let inside = |p: Point<Pixels>, b: Bounds<Pixels>| {
        b.left() <= p.x && p.x <= b.right() && b.top() <= p.y && p.y <= b.bottom()
    };
    let clamped = point(
        prefer.x.clamp(area.left() + px(1.), area.right() - px(1.)),
        prefer.y.clamp(area.top() + px(1.), area.bottom() - px(1.)),
    );
    if blockers.iter().all(|v| !inside(clamped, *v)) {
        return clamped;
    }
    let xs = [area.left() + px(1.), area.center().x, area.right() - px(1.)];
    let ys = [area.top() + px(1.), area.center().y, area.bottom() - px(1.)];
    for &y in &ys {
        for &x in &xs {
            let p = point(x, y);
            if inside(p, area) && blockers.iter().all(|v| !inside(p, *v)) {
                return p;
            }
        }
    }
    clamped
}

/// How far to scroll one axis so the control's span `lo..hi` shows inside the viewport
/// `view_lo..view_hi`, with a little room. A control that nearly fills the view keeps its
/// leading edge visible; a smaller one keeps its trailing edge inside.
fn along(lo: Pixels, hi: Pixels, view_lo: Pixels, view_hi: Pixels) -> Pixels {
    let room = px(16.);
    if lo < view_lo || (hi > view_hi && hi - lo + 2. * room > view_hi - view_lo) {
        // Above or left of the view, or so large that both margins do not fit: leading edge
        // just inside the view.
        view_lo + room - lo
    } else if hi > view_hi {
        // Below or right of the view: its trailing edge inside, with room.
        view_hi - hi - room
    } else {
        px(0.)
    }
}

/// The right stick: scrolls the list under the focus (the window's middle before the D-pad put
/// it anywhere) by `by`, a frame's worth.
pub(crate) fn scroll(by: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let size = window.viewport_size();
    let at = FOCUS_AT
        .get()
        .unwrap_or(point(size.width / 2., size.height / 2.));
    wheel(at, by, window, cx);
}

/// A wheel turn of `by` pixels at `at`, as a trackpad's, with the pointer put back after it so
/// hovers stay where the mouse is (as `glide` does).
fn wheel(at: Point<Pixels>, by: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let pointer = window.mouse_position();
    let modifiers = window.modifiers();
    window.dispatch_event(
        PlatformInput::Scroll(ScrollEvent {
            position: at,
            delta: ScrollDelta::Pixels(by),
            modifiers,
            touch_phase: TouchPhase::Moved,
            source: ScrollSource::Pointer,
        }),
        cx,
    );
    if pointer != at {
        window.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position: pointer,
                pressed_button: None,
                modifiers,
            }),
            cx,
        );
    }
}

/// A key pressed and let go, as the keyboard sends it: Enter presses the focused control, and
/// Escape goes back.
pub(crate) fn key(name: &'static str, window: &mut Window, cx: &mut App) {
    let Ok(keystroke) = Keystroke::parse(name) else {
        return;
    };
    window.dispatch_event(
        PlatformInput::KeyDown(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        }),
        cx,
    );
    window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
}

/// A on a text field: Steam's keyboard on a Steam Deck under Steam, which types into the window
/// as a keyboard does (`steam://open/keyboard`, as the game opens it). Elsewhere there is a
/// keyboard to type with.
fn steam_keyboard() {
    // Steam's Game Mode session (SteamOS and the other gamescope sessions) names itself
    // `gamescope` in XDG_CURRENT_DESKTOP.
    let game_mode = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktops| {
        desktops
            .split(':')
            .any(|desktop| desktop.eq_ignore_ascii_case("gamescope"))
    });
    let deck = std::env::var("SteamDeck").is_ok_and(|v| v == "1") || game_mode;
    if deck {
        let _ = std::process::Command::new("xdg-open")
            .arg("steam://open/keyboard")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
}

fn area(b: Bounds<Pixels>) -> f32 {
    f32::from(b.size.width) * f32::from(b.size.height)
}

/// Whether `inner` lies within `outer`.
fn nested(inner: Bounds<Pixels>, outer: Bounds<Pixels>) -> bool {
    inner.left() >= outer.left()
        && inner.right() <= outer.right()
        && inner.top() >= outer.top()
        && inner.bottom() <= outer.bottom()
}

/// The control the D-pad moves to from `from` in `dir`, among `candidates` (an index and where
/// it is): the nearest one ahead, those level with `from` across the move first, so a list goes
/// row by row and a grid stays in its column. Right from a row goes to the first button inside
/// it, and Left from its first button back to the row. All those ahead, the nearest first.
fn pick(from: Bounds<Pixels>, candidates: &[(usize, Bounds<Pixels>)], dir: Dir) -> Vec<usize> {
    // Each box as its span along the move (ahead is larger) and across it.
    let spans = |b: Bounds<Pixels>| {
        let (l, r, t, bo) = (
            f32::from(b.left()),
            f32::from(b.right()),
            f32::from(b.top()),
            f32::from(b.bottom()),
        );
        match dir {
            Dir::Down => ((t, bo), (l, r)),
            Dir::Up => ((-bo, -t), (l, r)),
            Dir::Right => ((l, r), (t, bo)),
            Dir::Left => ((-r, -l), (t, bo)),
        }
    };
    let ((f0, f1), (fp0, fp1)) = spans(from);
    let mut ahead: Vec<(usize, f32)> = candidates
        .iter()
        .filter_map(|&(i, b)| {
            let (inside, around) = (nested(b, from), nested(from, b));
            let from_left = f32::from(b.left()) - f32::from(from.left());
            match (inside, around) {
                (true, true) => return None,
                (true, false) => {
                    return (dir == Dir::Right && from_left > 0.).then_some((i, from_left))
                }
                (false, true) => {
                    return (dir == Dir::Left && from_left < 0.).then_some((i, -from_left))
                }
                (false, false) => {}
            }
            let ((c0, c1), (cp0, cp1)) = spans(b);
            // Ahead: past the middle of `from`, and not mostly overlapping it along the move.
            let slack = 0.5 * (f1 - f0).min(c1 - c0);
            if c0 < f1 - slack || (c0 + c1) / 2. <= (f0 + f1) / 2. {
                return None;
            }
            let gap = (c0 - f1).max(0.);
            let across_gap = (cp0.max(fp0) - cp1.min(fp1)).max(0.);
            let across_centres = ((cp0 + cp1) / 2. - (fp0 + fp1) / 2.).abs();
            Some((i, gap + 3. * across_gap + 0.05 * across_centres))
        })
        .collect();
    ahead.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    ahead.into_iter().map(|(i, _)| i).collect()
}

impl IntoElement for Mark {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Mark {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        // Over the whole control, out of its flow.
        let style = Style {
            position: Position::Absolute,
            inset: Edges::all(Length::Definite(px(0.).into())),
            ..Style::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        // Nothing on the frames no press waits for.
        if !RECORDING.get() {
            return;
        }
        // Its own focus handle, on its own dispatch node under the control's: the control's
        // handle contains it. A new one each time is enough, as it is read on this frame only.
        let mark = cx.focus_handle();
        window.set_focus_handle(&mark, cx);
        // Behind nothing of the control's (it blocks nothing): only what is in front of the
        // control hides it.
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let drawn = Drawn {
            window: window.window_handle().window_id(),
            kind: self.kind,
            field: self.field.clone(),
            mark,
            hitbox,
            bounds,
            clip: window.content_mask().bounds,
            viewports: VIEWPORT_STACK.with_borrow(Clone::clone),
        };
        DRAWN.with_borrow_mut(|d| d.push(drawn));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    use gpui::{div, prelude::*, Context, FocusHandle, Render, ScrollHandle};

    struct ScrollList {
        scroll: ScrollHandle,
        first: Option<FocusHandle>,
        second: Option<FocusHandle>,
        spacer: f32,
    }

    impl Render for ScrollList {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let first = self
                .first
                .get_or_insert_with(|| cx.focus_handle().tab_index(0).tab_stop(true))
                .clone();
            let second = self
                .second
                .get_or_insert_with(|| cx.focus_handle().tab_index(0).tab_stop(true))
                .clone();
            div()
                .relative()
                .child(super::viewport_scope(
                    div()
                        .id("viewport")
                        .debug_selector(|| "viewport".into())
                        .w(px(300.))
                        .h(px(300.))
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .id("first")
                                        .track_focus(&first)
                                        .h(px(40.))
                                        .child(super::mark(Kind::Control)),
                                )
                                .child(div().h(px(self.spacer)))
                                .child(
                                    div().overflow_x_hidden().child(
                                        div()
                                            .id("second")
                                            .debug_selector(|| "second".into())
                                            .track_focus(&second)
                                            .h(px(40.))
                                            .child(super::mark(Kind::Control)),
                                    ),
                                ),
                        ),
                ))
                // A fixed bar's mark: its root clip must not be taken for the list's viewport.
                .child(
                    div()
                        .absolute()
                        .left(px(0.))
                        .top(px(300.))
                        .w(px(300.))
                        .h(px(40.))
                        .child(super::mark(Kind::Control)),
                )
        }
    }

    #[cfg(debug_assertions)] // `debug_bounds`
    #[gpui::test]
    fn keyboard_tab_scrolls_the_focused_control_into_view(cx: &mut gpui::TestAppContext) {
        let (view, visual) = cx.add_window_view(|_, _| ScrollList {
            scroll: ScrollHandle::new(),
            first: None,
            second: None,
            spacer: 500.,
        });
        visual.run_until_parked();
        visual.update(|window, cx| {
            let first = view.read(cx).first.clone().expect("first focus handle");
            window.focus(&first, cx);
        });
        visual.run_until_parked();
        let viewport = visual.debug_bounds("viewport").expect("viewport bounds");
        let second_before = visual.debug_bounds("second").expect("second bounds");
        assert!(
            second_before.top() >= viewport.bottom(),
            "second starts below the viewport: {second_before:?} in {viewport:?}"
        );
        let pointer = std::cell::Cell::new(point(px(0.), px(0.)));
        visual.update(|window, cx| {
            assert_eq!(view.read(cx).scroll.offset().y, px(0.));
            pointer.set(window.mouse_position());
            super::tab(false, window, cx);
        });
        // Tab records the marks on one frame and answers on the next.
        visual.update(|window, cx| {
            let _ = window.simulate_next_frame(cx);
            let _ = window.simulate_next_frame(cx);
        });
        visual.run_until_parked();
        visual.update(|window, cx| {
            let second = view.read(cx).second.clone().expect("second focus handle");
            assert!(
                second.is_focused(window),
                "Tab moves focus to the second control"
            );
            assert_eq!(
                window.mouse_position(),
                pointer.get(),
                "Tab leaves the mouse where it was"
            );
            let offset = view.read(cx).scroll.offset();
            assert!(offset.y < px(0.), "Tab scrolls the list down: {offset:?}");
            let at = super::FOCUS_AT.get().expect("right stick point");
            assert!(
                at.y >= viewport.top() && at.y <= viewport.bottom(),
                "the right stick point stays in the viewport: {at:?} in {viewport:?}"
            );
        });
        let viewport = visual.debug_bounds("viewport").expect("viewport bounds");
        let bounds = visual.debug_bounds("second").expect("second bounds");
        assert!(
            bounds.top() >= viewport.top() && bounds.bottom() <= viewport.bottom(),
            "focused control lies within the viewport: {bounds:?} in {viewport:?}"
        );
    }

    #[cfg(debug_assertions)] // `debug_bounds`
    #[gpui::test]
    fn keyboard_tab_scrolls_a_partly_clipped_control_into_view(cx: &mut gpui::TestAppContext) {
        let (view, visual) = cx.add_window_view(|_, _| ScrollList {
            scroll: ScrollHandle::new(),
            first: None,
            second: None,
            spacer: 240.,
        });
        visual.run_until_parked();
        visual.update(|window, cx| {
            let first = view.read(cx).first.clone().expect("first focus handle");
            window.focus(&first, cx);
        });
        visual.run_until_parked();
        let viewport = visual.debug_bounds("viewport").expect("viewport bounds");
        let second_before = visual.debug_bounds("second").expect("second bounds");
        assert!(
            second_before.top() < viewport.bottom() && second_before.bottom() > viewport.bottom(),
            "second starts partly clipped at the viewport edge: {second_before:?} in {viewport:?}"
        );
        visual.update(|window, cx| {
            assert_eq!(view.read(cx).scroll.offset().y, px(0.));
            super::tab(false, window, cx);
        });
        visual.update(|window, cx| {
            let _ = window.simulate_next_frame(cx);
            let _ = window.simulate_next_frame(cx);
        });
        visual.run_until_parked();
        visual.update(|window, cx| {
            let second = view.read(cx).second.clone().expect("second focus handle");
            assert!(
                second.is_focused(window),
                "Tab moves focus to the second control"
            );
            let offset = view.read(cx).scroll.offset();
            assert!(offset.y < px(0.), "Tab scrolls the list down: {offset:?}");
        });
        let viewport = visual.debug_bounds("viewport").expect("viewport bounds");
        let bounds = visual.debug_bounds("second").expect("second bounds");
        assert!(
            bounds.top() >= viewport.top() && bounds.bottom() <= viewport.bottom(),
            "focused control lies within the viewport: {bounds:?} in {viewport:?}"
        );
    }

    #[cfg(debug_assertions)] // `debug_bounds`
    #[gpui::test]
    fn keyboard_tab_scrolls_a_horizontally_clipped_control_into_view(
        cx: &mut gpui::TestAppContext,
    ) {
        struct RowList {
            scroll: ScrollHandle,
            first: Option<FocusHandle>,
            second: Option<FocusHandle>,
        }

        impl Render for RowList {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let first = self
                    .first
                    .get_or_insert_with(|| cx.focus_handle().tab_index(0).tab_stop(true))
                    .clone();
                let second = self
                    .second
                    .get_or_insert_with(|| cx.focus_handle().tab_index(0).tab_stop(true))
                    .clone();
                div().relative().child(super::viewport_scope(
                    div()
                        .id("viewport")
                        .debug_selector(|| "viewport".into())
                        .w(px(300.))
                        .h(px(300.))
                        .overflow_x_scroll()
                        .track_scroll(&self.scroll)
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .w(px(400.))
                                .child(
                                    div()
                                        .id("first")
                                        .flex_none()
                                        .track_focus(&first)
                                        .w(px(40.))
                                        .h(px(40.))
                                        .child(super::mark(Kind::Control)),
                                )
                                .child(div().flex_none().w(px(280.)))
                                .child(
                                    div().overflow_x_hidden().child(
                                        div()
                                            .id("second")
                                            .flex_none()
                                            .debug_selector(|| "second".into())
                                            .track_focus(&second)
                                            .w(px(80.))
                                            .h(px(40.))
                                            .child(super::mark(Kind::Control)),
                                    ),
                                ),
                        ),
                ))
            }
        }

        let (view, visual) = cx.add_window_view(|_, _| RowList {
            scroll: ScrollHandle::new(),
            first: None,
            second: None,
        });
        visual.run_until_parked();
        visual.update(|window, cx| {
            let first = view.read(cx).first.clone().expect("first focus handle");
            window.focus(&first, cx);
        });
        visual.run_until_parked();
        let viewport = visual.debug_bounds("viewport").expect("viewport bounds");
        let second_before = visual.debug_bounds("second").expect("second bounds");
        assert!(
            second_before.left() >= viewport.right(),
            "second starts right of the viewport: {second_before:?} in {viewport:?}"
        );
        visual.update(|window, cx| {
            assert_eq!(view.read(cx).scroll.offset().x, px(0.));
            super::tab(false, window, cx);
        });
        visual.update(|window, cx| {
            let _ = window.simulate_next_frame(cx);
            let _ = window.simulate_next_frame(cx);
        });
        visual.run_until_parked();
        visual.update(|window, cx| {
            let second = view.read(cx).second.clone().expect("second focus handle");
            assert!(second.is_focused(window));
            let offset = view.read(cx).scroll.offset();
            assert!(offset.x < px(0.), "Tab scrolls the row left: {offset:?}");
        });
        let viewport = visual.debug_bounds("viewport").expect("viewport bounds");
        let bounds = visual.debug_bounds("second").expect("second bounds");
        assert!(
            bounds.left() >= viewport.left() && bounds.right() <= viewport.right(),
            "focused control lies within the viewport: {bounds:?} in {viewport:?}"
        );
    }

    #[cfg(debug_assertions)] // `debug_bounds`
    #[gpui::test]
    fn keyboard_tab_scrolls_an_enclosing_scroll_area(cx: &mut gpui::TestAppContext) {
        struct NestedScroll {
            outer: ScrollHandle,
            inner: ScrollHandle,
            first: Option<FocusHandle>,
            second: Option<FocusHandle>,
        }

        impl Render for NestedScroll {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let first = self
                    .first
                    .get_or_insert_with(|| cx.focus_handle().tab_index(0).tab_stop(true))
                    .clone();
                let second = self
                    .second
                    .get_or_insert_with(|| cx.focus_handle().tab_index(0).tab_stop(true))
                    .clone();
                super::viewport_scope(
                    div()
                        .id("outer")
                        .debug_selector(|| "outer".into())
                        .w(px(300.))
                        .h(px(200.))
                        .overflow_y_scroll()
                        .track_scroll(&self.outer)
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .id("first")
                                        .track_focus(&first)
                                        .h(px(40.))
                                        .child(super::mark(Kind::Control)),
                                )
                                .child(div().h(px(110.)))
                                .child(super::viewport_scope(
                                    div()
                                        .id("inner")
                                        .debug_selector(|| "inner".into())
                                        .w(px(300.))
                                        .h(px(100.))
                                        .overflow_y_scroll()
                                        .track_scroll(&self.inner)
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .child(div().h(px(60.)))
                                                .child(
                                                    div()
                                                        .id("second")
                                                        .debug_selector(|| "second".into())
                                                        .track_focus(&second)
                                                        .h(px(30.))
                                                        .child(super::mark(Kind::Control)),
                                                )
                                                .child(div().h(px(200.))),
                                        ),
                                ))
                                .child(div().h(px(100.))),
                        ),
                )
            }
        }

        let (view, visual) = cx.add_window_view(|_, _| NestedScroll {
            outer: ScrollHandle::new(),
            inner: ScrollHandle::new(),
            first: None,
            second: None,
        });
        visual.run_until_parked();
        visual.update(|window, cx| {
            let first = view.read(cx).first.clone().expect("first focus handle");
            window.focus(&first, cx);
        });
        visual.run_until_parked();
        let outer = visual.debug_bounds("outer").expect("outer bounds");
        let inner = visual.debug_bounds("inner").expect("inner bounds");
        let second = visual.debug_bounds("second").expect("second bounds");
        assert!(
            second.top() >= inner.top() && second.bottom() <= inner.bottom(),
            "second already fits inside the inner list: {second:?} in {inner:?}"
        );
        assert!(
            second.top() >= outer.bottom(),
            "second starts hidden below the outer scroll area: {second:?} in {outer:?}"
        );
        visual.update(|window, cx| {
            super::tab(false, window, cx);
        });
        visual.update(|window, cx| {
            for _ in 0..6 {
                let _ = window.simulate_next_frame(cx);
            }
        });
        visual.run_until_parked();
        visual.update(|window, cx| {
            let second = view.read(cx).second.clone().expect("second focus handle");
            assert!(second.is_focused(window));
            assert!(
                view.read(cx).outer.offset().y < px(0.),
                "the enclosing scroll area scrolls down"
            );
            assert_eq!(
                view.read(cx).inner.offset().y,
                px(0.),
                "the inner list stays where it was"
            );
        });
        let outer = visual.debug_bounds("outer").expect("outer bounds");
        let bounds = visual.debug_bounds("second").expect("second bounds");
        assert!(
            bounds.top() >= outer.top() && bounds.bottom() <= outer.bottom(),
            "focused control lies within the outer scroll area: {bounds:?} in {outer:?}"
        );
    }

    #[cfg(debug_assertions)] // `debug_bounds`
    #[gpui::test]
    fn keyboard_tab_keeps_a_clipped_control_in_its_own_list(cx: &mut gpui::TestAppContext) {
        struct TwoLists {
            a_scroll: ScrollHandle,
            b_scroll: ScrollHandle,
            first: Option<FocusHandle>,
            second: Option<FocusHandle>,
        }

        impl Render for TwoLists {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let first = self
                    .first
                    .get_or_insert_with(|| cx.focus_handle().tab_index(0).tab_stop(true))
                    .clone();
                let second = self
                    .second
                    .get_or_insert_with(|| cx.focus_handle().tab_index(0).tab_stop(true))
                    .clone();
                div()
                    .flex()
                    .flex_col()
                    .child(super::viewport_scope(
                        div()
                            .id("list-a")
                            .debug_selector(|| "list-a".into())
                            .w(px(300.))
                            .h(px(250.))
                            .overflow_y_scroll()
                            .track_scroll(&self.a_scroll)
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .id("first")
                                            .track_focus(&first)
                                            .h(px(40.))
                                            .child(super::mark(Kind::Control)),
                                    )
                                    .child(div().h(px(500.))),
                            ),
                    ))
                    .child(super::viewport_scope(
                        div()
                            .id("list-b")
                            .debug_selector(|| "list-b".into())
                            .w(px(300.))
                            .h(px(250.))
                            .overflow_y_scroll()
                            .track_scroll(&self.b_scroll)
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .id("second")
                                            .debug_selector(|| "second".into())
                                            .track_focus(&second)
                                            .h(px(40.))
                                            .child(super::mark(Kind::Control)),
                                    )
                                    .child(div().h(px(500.))),
                            ),
                    ))
            }
        }

        let (view, visual) = cx.add_window_view(|_, _| TwoLists {
            a_scroll: ScrollHandle::new(),
            b_scroll: ScrollHandle::new(),
            first: None,
            second: None,
        });
        visual.run_until_parked();
        visual.update(|window, cx| {
            let first = view.read(cx).first.clone().expect("first focus handle");
            window.focus(&first, cx);
            let scroll = view.read(cx).b_scroll.clone();
            scroll.set_offset(point(px(0.), px(-20.)));
            view.update(cx, |_, cx| cx.notify());
        });
        visual.run_until_parked();
        let list_b = visual.debug_bounds("list-b").expect("list-b bounds");
        let second_before = visual.debug_bounds("second").expect("second bounds");
        assert!(
            second_before.top() < list_b.top() && second_before.bottom() > list_b.top(),
            "second straddles the top edge of list B: {second_before:?} in {list_b:?}"
        );
        visual.update(|window, cx| {
            super::tab(false, window, cx);
        });
        visual.update(|window, cx| {
            let _ = window.simulate_next_frame(cx);
            let _ = window.simulate_next_frame(cx);
        });
        visual.run_until_parked();
        visual.update(|window, cx| {
            let second = view.read(cx).second.clone().expect("second focus handle");
            assert!(second.is_focused(window));
            assert_eq!(
                view.read(cx).a_scroll.offset().y,
                px(0.),
                "list A stays where it was"
            );
            assert_eq!(
                view.read(cx).b_scroll.offset().y,
                px(0.),
                "list B scrolls its row fully into view"
            );
        });
        let list_b = visual.debug_bounds("list-b").expect("list-b bounds");
        let bounds = visual.debug_bounds("second").expect("second bounds");
        assert!(
            bounds.top() >= list_b.top() && bounds.bottom() <= list_b.bottom(),
            "focused control lies within list B: {bounds:?} in {list_b:?}"
        );
    }

    #[cfg(debug_assertions)] // `debug_bounds`
    #[gpui::test]
    fn keyboard_tab_avoids_a_sibling_scroll_area_when_scrolling_its_parent(
        cx: &mut gpui::TestAppContext,
    ) {
        struct SiblingList {
            outer: ScrollHandle,
            picker: ScrollHandle,
            first: Option<FocusHandle>,
            second: Option<FocusHandle>,
        }

        impl Render for SiblingList {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let first = self
                    .first
                    .get_or_insert_with(|| cx.focus_handle().tab_index(0).tab_stop(true))
                    .clone();
                let second = self
                    .second
                    .get_or_insert_with(|| cx.focus_handle().tab_index(0).tab_stop(true))
                    .clone();
                super::viewport_scope(
                    div()
                        .id("outer")
                        .debug_selector(|| "outer".into())
                        .w(px(300.))
                        .h(px(200.))
                        .overflow_y_scroll()
                        .track_scroll(&self.outer)
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .id("first")
                                        .track_focus(&first)
                                        .h(px(40.))
                                        .child(super::mark(Kind::Control)),
                                )
                                .child(super::viewport_scope(
                                    div()
                                        .id("picker")
                                        .debug_selector(|| "picker".into())
                                        .mt(px(80.))
                                        .h(px(150.))
                                        .flex_none()
                                        .overflow_y_scroll()
                                        .track_scroll(&self.picker)
                                        .on_scroll(|_, _, cx| cx.stop_propagation())
                                        .child(div().h(px(400.))),
                                ))
                                .child(div().h(px(300.)))
                                .child(
                                    div()
                                        .id("second")
                                        .debug_selector(|| "second".into())
                                        .track_focus(&second)
                                        .h(px(40.))
                                        .child(super::mark(Kind::Control)),
                                ),
                        ),
                )
            }
        }

        let (view, visual) = cx.add_window_view(|_, _| SiblingList {
            outer: ScrollHandle::new(),
            picker: ScrollHandle::new(),
            first: None,
            second: None,
        });
        visual.run_until_parked();
        visual.update(|window, cx| {
            let first = view.read(cx).first.clone().expect("first focus handle");
            window.focus(&first, cx);
        });
        visual.run_until_parked();
        let outer = visual.debug_bounds("outer").expect("outer bounds");
        let second = visual.debug_bounds("second").expect("second bounds");
        assert!(
            second.top() >= outer.bottom(),
            "second starts hidden below the outer scroll area: {second:?} in {outer:?}"
        );
        visual.update(|window, cx| {
            assert_eq!(view.read(cx).outer.offset().y, px(0.));
            super::tab(false, window, cx);
        });
        visual.update(|window, cx| {
            for _ in 0..4 {
                let _ = window.simulate_next_frame(cx);
            }
        });
        visual.run_until_parked();
        visual.update(|window, cx| {
            let second = view.read(cx).second.clone().expect("second focus handle");
            assert!(second.is_focused(window));
            assert!(
                view.read(cx).outer.offset().y < px(0.),
                "the parent scroll area scrolls instead of the sibling picker"
            );
            assert_eq!(
                view.read(cx).picker.offset().y,
                px(0.),
                "the sibling picker stays where it was"
            );
        });
        let outer = visual.debug_bounds("outer").expect("outer bounds");
        let bounds = visual.debug_bounds("second").expect("second bounds");
        assert!(
            bounds.top() >= outer.top() && bounds.bottom() <= outer.bottom(),
            "focused control lies within the outer scroll area: {bounds:?} in {outer:?}"
        );
    }

    #[cfg(debug_assertions)] // `debug_bounds`
    #[gpui::test]
    fn keyboard_tab_brings_back_a_list_scrolled_out_of_its_parent(cx: &mut gpui::TestAppContext) {
        struct PickerAbove {
            outer: ScrollHandle,
            inner: ScrollHandle,
            row: Option<FocusHandle>,
            below: Option<FocusHandle>,
        }

        impl Render for PickerAbove {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let row = self
                    .row
                    .get_or_insert_with(|| cx.focus_handle().tab_index(0).tab_stop(true))
                    .clone();
                let below = self
                    .below
                    .get_or_insert_with(|| cx.focus_handle().tab_index(0).tab_stop(true))
                    .clone();
                let picker = div()
                    .id("inner")
                    .debug_selector(|| "inner".into())
                    .flex_none()
                    .w(px(300.))
                    .h(px(100.))
                    .overflow_y_scroll()
                    .track_scroll(&self.inner)
                    .child(div().h(px(200.)))
                    .child(
                        div()
                            .id("row")
                            .debug_selector(|| "row".into())
                            .track_focus(&row)
                            .h(px(40.))
                            .child(super::mark(Kind::Control)),
                    );
                super::viewport_scope(
                    div()
                        .id("outer")
                        .debug_selector(|| "outer".into())
                        .flex()
                        .flex_col()
                        .w(px(300.))
                        .h(px(200.))
                        .overflow_y_scroll()
                        .track_scroll(&self.outer)
                        .child(super::viewport_scope(picker))
                        .child(div().flex_none().h(px(500.)))
                        .child(
                            div()
                                .id("below")
                                .flex_none()
                                .track_focus(&below)
                                .h(px(40.))
                                .child(super::mark(Kind::Control)),
                        ),
                )
            }
        }

        let (view, visual) = cx.add_window_view(|_, _| PickerAbove {
            outer: ScrollHandle::new(),
            inner: ScrollHandle::new(),
            row: None,
            below: None,
        });
        visual.run_until_parked();
        visual.update(|window, cx| {
            view.read(cx).outer.set_offset(point(px(0.), px(-440.)));
            let below = view.read(cx).below.clone().expect("focus handle below");
            window.focus(&below, cx);
            window.refresh();
        });
        visual.run_until_parked();
        visual.update(|window, cx| super::tab(true, window, cx));
        for _ in 0..10 {
            visual.update(|window, cx| {
                let _ = window.simulate_next_frame(cx);
            });
            visual.run_until_parked();
        }
        let outer = visual.debug_bounds("outer").expect("outer bounds");
        let inner = visual.debug_bounds("inner").expect("inner bounds");
        let row = visual.debug_bounds("row").expect("row bounds");
        let shown = inner.intersect(&outer);
        assert!(
            row.top() >= shown.top() && row.bottom() <= shown.bottom(),
            "the row shows in both lists: {row:?} in {shown:?}"
        );
    }

    #[test]
    fn a_nearly_full_control_keeps_its_leading_edge_in_view() {
        let view = rect(0., 0., 300., 300.);
        let target = rect(0., 280., 300., 290.);
        let by = along(target.top(), target.bottom(), view.top(), view.bottom());
        assert!(
            target.top() + by >= view.top(),
            "the leading edge stays in view: {by:?}"
        );
        let small = rect(0., 280., 300., 40.);
        let by = along(small.top(), small.bottom(), view.top(), view.bottom());
        assert!(
            small.top() + by >= view.top() && small.bottom() + by <= view.bottom(),
            "a control that fits with its room stays fully in view: {by:?}"
        );
    }

    #[test]
    fn the_d_pad_moves_to_the_nearest_control_that_way() {
        // A top bar of three tabs; under it a list of two rows on the left and Play on the
        // right, level with the first row; at the bottom a wide button.
        let tabs = [
            rect(0., 0., 80., 30.),
            rect(90., 0., 80., 30.),
            rect(180., 0., 80., 30.),
        ];
        let rows = [rect(0., 50., 160., 40.), rect(0., 100., 160., 40.)];
        let play = rect(200., 50., 120., 50.);
        let wide = rect(0., 160., 320., 40.);
        let all: Vec<(usize, Bounds<Pixels>)> =
            [tabs[0], tabs[1], tabs[2], rows[0], rows[1], play, wide]
                .into_iter()
                .enumerate()
                .collect();
        let from = |b: Bounds<Pixels>, dir| {
            let others: Vec<_> = all.iter().copied().filter(|&(_, o)| o != b).collect();
            pick(b, &others, dir).first().copied()
        };
        // Along the tab bar, and nothing past its end.
        assert_eq!(from(tabs[0], Dir::Right), Some(1));
        assert_eq!(from(tabs[2], Dir::Right), None);
        // Down a list row by row, not to Play beside it.
        assert_eq!(from(rows[0], Dir::Down), Some(4));
        assert_eq!(from(rows[0], Dir::Right), Some(5));
        // From Play, left goes to the row level with it; up to the tab above it.
        assert_eq!(from(play, Dir::Left), Some(3));
        assert_eq!(from(play, Dir::Up), Some(2));
        // The wide button is below everything, and up from it is the row above it.
        assert_eq!(from(play, Dir::Down), Some(6));
        assert_eq!(from(wide, Dir::Up), Some(4));
        assert_eq!(from(wide, Dir::Down), None);

        // A row with two buttons at its right end, and a row under it.
        let row = rect(0., 0., 400., 50.);
        let (join, more) = (rect(300., 10., 50., 30.), rect(355., 10., 30., 30.));
        let next = rect(0., 60., 400., 50.);
        let all = [(0, row), (1, join), (2, more), (3, next)];
        let from = |b: Bounds<Pixels>, dir| {
            let others: Vec<_> = all.iter().copied().filter(|&(_, o)| o != b).collect();
            pick(b, &others, dir).first().copied()
        };
        // Into the row's buttons and along them, back out to the row, and down from the row.
        assert_eq!(from(row, Dir::Right), Some(1));
        assert_eq!(from(join, Dir::Right), Some(2));
        assert_eq!(from(more, Dir::Left), Some(1));
        assert_eq!(from(join, Dir::Left), Some(0));
        assert_eq!(from(row, Dir::Down), Some(3));
    }
}
