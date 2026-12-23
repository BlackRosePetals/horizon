//! The profiler pie chart (26.4 `ProfilerPieChart`, F3+1): where the frames
//! went since the chart opened, as a tree under `root` (`ContinuousProfiler`,
//! `FilledProfileResults.getTimes`), drawn bottom right with one coloured
//! slice and line per section (`GuiProfilerChartRenderer`, `ResultField`).
//! The number keys open a section and 0 goes back up
//! (`profilerPieChartKeyPress`).
//!
//! Horizon's frame is not built like Java's, so the sections are the render
//! thread's named spans ([`crate::spans`]): `tick` with its `tick_*` steps,
//! `prepare`, `renderer`, `update_world` and so on. They are recorded only
//! while the chart collects, so it costs nothing while it is closed.
use crate::{
    font::Font,
    hud_layout::{GuiDraw, GuiVertex, fill},
    spans::{self, Span},
    text::Text,
};
use std::{borrow::Cow, time::Duration};

/// `ProfilerPieChart.RADIUS`.
const RADIUS: f32 = 105.0;
/// `ProfilerPieChart.PIE_CHART_THICKNESS`.
const THICKNESS: f32 = 10.0;
/// Half of `ProfilerPieChart.WIDTH`.
const HALF_WIDTH: i32 = 130;
const MARGIN: i32 = 5;
const LINE: i32 = 9;
/// `chartHalfSizeY`.
const HALF_HEIGHT: i32 = 62;
/// `SUBSEQUENT_LINES_INDENT`.
const INDENT: i32 = 10;
/// The fill behind the chart and its lines (`-1873784752`).
const BACKDROP: u32 = 0x9050_5050;
const WHITE: u32 = 0xFFFF_FFFF;
/// The section a parent's own time goes to: what no child of it measured.
pub const UNSPECIFIED: &str = "unspecified";
/// The tree's top node, every frame.
pub const ROOT: &str = "root";
/// The bottom offset when no chart sits under the pie.
pub const BOTTOM_OFFSET: i32 = 10;
/// `AbstractDebugChart.getFullHeight`: the offset above a TPS or ping chart.
pub const OVER_CHART_OFFSET: i32 = 60 + 9;

/// One section of the profile (`ActiveProfiler.PathEntry`): its time summed
/// over every frame, and the sections that ran inside it.
#[derive(Clone, Debug)]
struct Node {
    name: &'static str,
    nanos: u64,
    children: Vec<usize>,
}

/// What every frame since the chart opened spent its time in; node 0 is
/// `root`, a whole frame.
#[derive(Clone, Debug)]
pub struct FrameProfile {
    nodes: Vec<Node>,
}
impl Default for FrameProfile {
    fn default() -> Self {
        Self {
            nodes: vec![Node {
                name: ROOT,
                nanos: 0,
                children: Vec::new(),
            }],
        }
    }
}

/// One line of the chart (`ResultField`): the share of its parent
/// (`percentage`) and of the whole frame (`global_percentage`).
#[derive(Clone, Debug, PartialEq)]
pub struct ResultField {
    pub name: Cow<'static, str>,
    pub percentage: f64,
    pub global_percentage: f64,
}
impl ResultField {
    /// `ResultField.getColor`: from the name's Java hash, always opaque.
    pub fn color(&self) -> u32 {
        (java_hash(&self.name) as u32 & 0x00AA_AAAA).wrapping_add(0xFF44_4444)
    }
}

/// `String.hashCode`.
fn java_hash(s: &str) -> i32 {
    s.encode_utf16().fold(0i32, |h, unit| {
        h.wrapping_mul(31).wrapping_add(i32::from(unit))
    })
}

impl FrameProfile {
    /// Whether no frame was added yet.
    pub fn is_empty(&self) -> bool {
        self.nodes[0].nanos == 0 && self.nodes[0].children.is_empty()
    }
    /// The child of `parent` named `name`, made when missing.
    fn child(&mut self, parent: usize, name: &'static str) -> usize {
        if let Some(&at) = self.nodes[parent]
            .children
            .iter()
            .find(|&&c| self.nodes[c].name == name)
        {
            return at;
        }
        self.nodes.push(Node {
            name,
            nanos: 0,
            children: Vec::new(),
        });
        let at = self.nodes.len() - 1;
        self.nodes[parent].children.push(at);
        at
    }
    /// Adds `nanos` to the section at `path` below `root` (`root` itself for
    /// an empty path), making the sections on the way with no time of their
    /// own: a profiler's entries (`ActiveProfiler.PathEntry`), as the parity
    /// probe feeds them.
    pub fn add(&mut self, path: &[&'static str], nanos: u64) {
        let at = path.iter().fold(0, |at, name| self.child(at, name));
        self.nodes[at].nanos += nanos;
    }
    /// Adds one frame of `frame` wall time and the spans recorded in it
    /// (each after the spans inside it, one level deeper: [`spans::take_raw`]).
    /// A span whose enclosing span did not end in the frame sits under `root`.
    pub fn add_frame(&mut self, frame: Duration, spans: &[Span]) {
        self.nodes[0].nanos += frame.as_nanos() as u64;
        // Each span's enclosing span: the next one recorded at a lower depth.
        let mut parent = vec![None; spans.len()];
        let mut open: Vec<usize> = Vec::new();
        for (i, span) in spans.iter().enumerate() {
            while let Some(&j) = open.last()
                && spans[j].depth > span.depth
            {
                open.pop();
                parent[j] = Some(i);
            }
            open.push(i);
        }
        // Parents come after their children: walk back so each parent's node exists first.
        let mut node_of = vec![0usize; spans.len()];
        for i in (0..spans.len()).rev() {
            let up = parent[i].map_or(0, |p| node_of[p]);
            let at = self.child(up, spans[i].name);
            self.nodes[at].nanos += (f64::from(spans[i].ms) * 1e6) as u64;
            node_of[i] = at;
        }
    }
    /// The node at `path` (names under `root`), if the profile has it.
    fn find(&self, path: &[&str]) -> Option<usize> {
        path.iter().try_fold(0, |at, name| {
            self.nodes[at]
                .children
                .iter()
                .copied()
                .find(|&c| self.nodes[c].name == *name)
        })
    }
    /// `FilledProfileResults.getTimes`: the node at `path` first (its whole
    /// path as its name), then its sections, the biggest first, with
    /// `unspecified` for the time none of them measured.
    pub fn times(&self, path: &[&'static str]) -> Vec<ResultField> {
        let mut global = self.nodes[0].nanos;
        let node = self.find(path);
        let own = node.map_or(0, |n| self.nodes[n].nanos);
        let children: &[usize] = node.map_or(&[], |n| &self.nodes[n].children);
        let mut total: u64 = children.iter().map(|&c| self.nodes[c].nanos).sum();
        let measured = total as f32;
        total = total.max(own);
        global = global.max(total);
        // As Java divides: a section with no time at all shows NaN.
        let share = |nanos: f64, of: u64| nanos * 100.0 / of as f64;
        let mut list: Vec<ResultField> = children
            .iter()
            .map(|&c| {
                let nanos = self.nodes[c].nanos as f64;
                ResultField {
                    name: Cow::Borrowed(self.nodes[c].name),
                    percentage: share(nanos, total),
                    global_percentage: share(nanos, global),
                }
            })
            .collect();
        if total as f32 > measured {
            let rest = f64::from(total as f32 - measured);
            list.push(ResultField {
                name: Cow::Borrowed(UNSPECIFIED),
                percentage: share(rest, total),
                global_percentage: share(rest, global),
            });
        }
        // `ResultField.compareTo`: the biggest share first; ties (and NaN, which a
        // whole list shares) by name, backwards.
        list.sort_by(|a, b| {
            if b.percentage < a.percentage {
                std::cmp::Ordering::Less
            } else if b.percentage > a.percentage {
                std::cmp::Ordering::Greater
            } else {
                b.name.cmp(&a.name)
            }
        });
        let mut name = String::from(ROOT);
        for segment in path {
            name.push('\u{1e}');
            name.push_str(segment);
        }
        list.insert(
            0,
            ResultField {
                name: Cow::Owned(name),
                percentage: 100.0,
                global_percentage: share(total as f64, global),
            },
        );
        list
    }
}

/// `DebugScreenOverlay.renderProfilerChart` and its `ProfilerPieChart`.
#[derive(Clone, Debug, Default)]
pub struct ProfilerChart {
    /// `renderProfilerChart` (F3+1).
    pub shown: bool,
    /// The profile since the chart started collecting (`fpsPieProfiler`).
    profile: FrameProfile,
    /// Whether the last frame collected: this frame's spans were recorded.
    collecting: bool,
    /// `profilerTreePath` below `root`.
    path: Vec<&'static str>,
}
impl ProfilerChart {
    /// A chart showing `profile` (`setPieChartResults`), as the parity probe
    /// drives it.
    pub fn showing(profile: FrameProfile) -> Self {
        Self {
            shown: true,
            profile,
            collecting: true,
            path: Vec::new(),
        }
    }
    /// The lines it shows now (`getTimes` of the open section), `None` while
    /// hidden or before its first frame.
    pub fn lines(&self) -> Option<Vec<ResultField>> {
        self.results()
    }
    /// `toggleProfilerChart`; `overlay` is the debug overlay's visibility.
    pub fn toggle(&mut self, overlay: &mut bool) {
        self.shown = !*overlay || !self.shown;
        if self.shown {
            *overlay = true;
        }
    }
    /// `showProfilerChart`.
    pub fn collects(&self, overlay: bool) -> bool {
        overlay && self.shown
    }
    /// The end of a frame on the render thread (`Minecraft.constructProfiler`
    /// and `finishProfilers`): while the chart shows, the frame's wall time and
    /// its spans add to the profile; otherwise the profile is dropped. The
    /// chart asks the render thread for its spans only while it collects
    /// ([`spans::record_for_chart`], apart from any capture's request), so a
    /// closed chart costs nothing; the first frame after it opens may have
    /// recorded no spans and is left out.
    pub fn frame(&mut self, overlay: bool, frame: Duration, spans: &[Span]) {
        if !self.collects(overlay) {
            if std::mem::take(&mut self.collecting) {
                spans::record_for_chart(false);
                self.profile = FrameProfile::default();
            }
            return;
        }
        if std::mem::replace(&mut self.collecting, true) {
            self.profile.add_frame(frame, spans);
        } else {
            spans::record_for_chart(true);
        }
    }
    /// The open section's path below `root` (`profilerTreePath`).
    pub fn path(&self) -> &[&'static str] {
        &self.path
    }
    /// The lines the chart shows now, `None` while it is hidden or before its
    /// first frame.
    fn results(&self) -> Option<Vec<ResultField>> {
        (self.shown && self.collecting && !self.profile.is_empty())
            .then(|| self.profile.times(&self.path))
    }
    /// `profilerPieChartKeyPress`: a number key opens that section (not
    /// `unspecified`), 0 goes back up (never above `root`).
    pub fn key_press(&mut self, digit: u8) {
        let Some(mut list) = self.results() else {
            return;
        };
        list.remove(0);
        if digit == 0 {
            self.path.pop();
        } else if let Some(field) = list.get(usize::from(digit) - 1)
            && field.name != UNSPECIFIED
            && let Cow::Borrowed(name) = field.name
        {
            self.path.push(name);
        }
    }
    /// `ProfilerPieChart.extractRenderState` on a `width` x `height` GUI,
    /// `bottom_offset` above its bottom.
    pub fn draw(&self, font: &Font, width: i32, height: i32, bottom_offset: i32) -> Vec<GuiDraw> {
        let Some(mut list) = self.results() else {
            return Vec::new();
        };
        let current = list.remove(0);
        let center_x = width - HALF_WIDTH - 10;
        let (left, right) = (center_x - HALF_WIDTH, center_x + HALF_WIDTH);
        let bottom = height - bottom_offset - MARGIN;
        let text_top = bottom - list.len() as i32 * LINE;
        let center_y = text_top - HALF_HEIGHT - MARGIN;
        let global = format!("{}%", percent(current.global_percentage));
        let global_width = font.width(&global) as i32;
        let prefix_width = font.width("[0] ") as i32;
        let top_max = right - global_width - MARGIN - left - prefix_width;
        let name = current.name.replace('\u{1e}', ".");
        let lines = split_node_name(font, &name, top_max, top_max - INDENT);
        let name_top = center_y - HALF_HEIGHT - (lines.len() as i32 - 1) * LINE;
        let mut out = vec![fill(
            left - MARGIN,
            name_top - MARGIN,
            right + MARGIN,
            bottom + MARGIN,
            BACKDROP,
        )];
        out.push(GuiDraw::Triangles(pie(
            &list,
            center_x as f32,
            center_y as f32,
        )));
        let prefix = if name != UNSPECIFIED && name != ROOT {
            "[0] "
        } else {
            ""
        };
        let first = lines.first().map_or("", String::as_str);
        text(&mut out, format!("{prefix}{first}"), left, name_top, WHITE);
        for (i, line) in lines.iter().enumerate().skip(1) {
            let x = left + INDENT + prefix_width;
            text(&mut out, line.clone(), x, name_top + i as i32 * LINE, WHITE);
        }
        text(&mut out, global, right - global_width, name_top, WHITE);
        for (i, field) in list.iter().enumerate() {
            let y = text_top + i as i32 * LINE;
            let color = field.color();
            let label = if field.name == UNSPECIFIED {
                format!("[?] {}", field.name)
            } else {
                format!("[{}] {}", i + 1, field.name)
            };
            text(&mut out, label, left, y, color);
            let share = format!("{}%", percent(field.percentage));
            let x = right - 50 - font.width(&share) as i32;
            text(&mut out, share, x, y, color);
            let share = format!("{}%", percent(field.global_percentage));
            let x = right - font.width(&share) as i32;
            text(&mut out, share, x, y, color);
        }
        out
    }
}

/// `PERCENTAGE_FORMAT`, `DecimalFormat("##0.00")` in the root locale.
pub fn percent(value: f64) -> String {
    format!("{value:.2}")
}

fn text(out: &mut Vec<GuiDraw>, s: String, x: i32, y: i32, color: u32) {
    out.push(GuiDraw::Text {
        text: Text::literal(s),
        x,
        y,
        color,
        shadow: true,
    });
}

/// `ProfilerPieChart.splitNodeName`: the path cut at its dots into lines no
/// wider than `first_max` (the first) and `max` (the others); a name wider
/// than a line gets one of its own.
fn split_node_name(font: &Font, name: &str, first_max: i32, max: i32) -> Vec<String> {
    let names: Vec<&str> = name.split('.').collect();
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut i = 0;
    while i < names.len() {
        let piece = if i == 0 {
            names[i].to_owned()
        } else {
            format!(".{}", names[i])
        };
        let longer = format!("{line}{piece}");
        let limit = if lines.is_empty() { first_max } else { max };
        if font.width(&longer) as i32 > limit {
            if line.is_empty() {
                lines.push(piece);
                i += 1;
            } else {
                lines.push(std::mem::take(&mut line));
            }
        } else {
            line = longer;
            i += 1;
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// `GuiProfilerChartRenderer.renderToTexture` around (`cx`, `cy`): each
/// section a slice of a flat ellipse, from the bottom towards the right (y
/// grows downwards), with a darker rim 10 pixels deep on the front half.
fn pie(list: &[ResultField], cx: f32, cy: f32) -> Vec<[GuiVertex; 3]> {
    let point = |percent: f64| {
        let dir = (percent * f64::from(std::f32::consts::TAU) / 100.0) as f32;
        (dir.sin() * RADIUS, dir.cos() * RADIUS * 0.5)
    };
    let vertex = |(x, y): (f32, f32), argb: u32| GuiVertex {
        pos: [cx + x, cy + y],
        argb,
    };
    let mut out = Vec::new();
    let mut total = 0.0;
    for field in list {
        let (start, slice) = (total, field.percentage);
        total += slice;
        let steps = (slice / 4.0).floor() as i32 + 1;
        let color = field.color();
        let shade = multiply(color, 0xFF80_8080);
        let at = |j: i32| point(start + slice * f64::from(j) / f64::from(steps));
        for j in (1..=steps).rev() {
            out.push([
                vertex((0.0, 0.0), color),
                vertex(at(j), color),
                vertex(at(j - 1), color),
            ]);
        }
        for j in (1..=steps).rev() {
            let ((x0, y0), (x1, y1)) = (at(j), at(j - 1));
            if (y0 + y1) / 2.0 >= 0.0 {
                let corners = [
                    vertex((x0, y0), shade),
                    vertex((x0, y0 + THICKNESS), shade),
                    vertex((x1, y1 + THICKNESS), shade),
                    vertex((x1, y1), shade),
                ];
                out.push([corners[0], corners[1], corners[2]]);
                out.push([corners[0], corners[2], corners[3]]);
            }
        }
    }
    out
}

/// `ARGB.multiply`: each channel times the other's, over 255.
fn multiply(a: u32, b: u32) -> u32 {
    let channel = |shift: u32| (((a >> shift) & 255) * ((b >> shift) & 255) / 255) << shift;
    channel(24) | channel(16) | channel(8) | channel(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(name: &'static str, ms: f32, depth: u8) -> Span {
        Span {
            name,
            ms,
            cpu_ms: None,
            depth,
        }
    }

    /// One 20 ms frame: a 10 ms tick holding 6 ms of mobs and 1 ms of items,
    /// then 5 ms of rendering; another frame ticks twice.
    fn profile() -> FrameProfile {
        let mut p = FrameProfile::default();
        p.add_frame(
            Duration::from_millis(20),
            &[
                span("tick_mobs", 6.0, 1),
                span("tick_items", 1.0, 1),
                span("tick", 10.0, 0),
                span("renderer", 5.0, 0),
            ],
        );
        p.add_frame(
            Duration::from_millis(20),
            &[
                span("tick", 2.0, 0),
                span("tick_mobs", 2.0, 1),
                span("tick", 4.0, 0),
                span("renderer", 5.0, 0),
            ],
        );
        p
    }

    fn rows(list: &[ResultField]) -> Vec<(String, f64, f64)> {
        list.iter()
            .map(|f| {
                let round = |v: f64| (v * 100.0).round() / 100.0;
                (
                    f.name.to_string(),
                    round(f.percentage),
                    round(f.global_percentage),
                )
            })
            .collect()
    }

    #[test]
    fn the_root_splits_into_its_spans_and_what_none_measured() {
        // 40 ms of frames: tick 16, renderer 10, 14 unmeasured.
        assert_eq!(
            rows(&profile().times(&[])),
            [
                ("root".into(), 100.0, 100.0),
                ("tick".into(), 40.0, 40.0),
                ("unspecified".into(), 35.0, 35.0),
                ("renderer".into(), 25.0, 25.0),
            ]
        );
    }

    #[test]
    fn a_section_shares_its_own_time_and_the_frames() {
        // tick: 16 ms, 8 of mobs (both ticks of the second frame add up), 1 of items.
        let list = profile().times(&["tick"]);
        assert_eq!(
            rows(&list),
            [
                ("root\u{1e}tick".into(), 100.0, 40.0),
                ("tick_mobs".into(), 50.0, 20.0),
                ("unspecified".into(), 43.75, 17.5),
                ("tick_items".into(), 6.25, 2.5),
            ]
        );
        // A leaf's time is all unspecified; a missing path reads as an empty node.
        assert_eq!(
            rows(&profile().times(&["tick", "tick_items"])),
            [
                ("root\u{1e}tick\u{1e}tick_items".into(), 100.0, 2.5),
                ("unspecified".into(), 100.0, 2.5),
            ]
        );
        assert_eq!(
            rows(&profile().times(&["gone"])),
            [("root\u{1e}gone".into(), 100.0, 0.0)]
        );
    }

    #[test]
    fn sections_measured_beyond_their_parent_count_as_its_time() {
        // Spans that add up past the frame (a span from before the frame's clock).
        let mut p = FrameProfile::default();
        p.add_frame(
            Duration::from_millis(10),
            &[span("a", 9.0, 0), span("b", 6.0, 0)],
        );
        assert_eq!(
            rows(&p.times(&[])),
            [
                ("root".into(), 100.0, 100.0),
                ("a".into(), 60.0, 60.0),
                ("b".into(), 40.0, 40.0),
            ]
        );
    }

    #[test]
    fn equal_shares_order_by_name_backwards() {
        let mut p = FrameProfile::default();
        p.add_frame(
            Duration::from_millis(4),
            &[span("alpha", 2.0, 0), span("beta", 2.0, 0)],
        );
        let names: Vec<_> = p.times(&[]).iter().map(|f| f.name.to_string()).collect();
        assert_eq!(names, ["root", "beta", "alpha"]);
    }

    #[test]
    fn colours_come_from_the_java_hash_of_the_name() {
        let field = |name: &'static str| ResultField {
            name: Cow::Borrowed(name),
            percentage: 0.0,
            global_percentage: 0.0,
        };
        // "tick".hashCode() = 3559837 = 0x36519D; & 0xAAAAAA = 0x220088.
        assert_eq!(field("tick").color(), 0xFF66_44CC);
        // "unspecified".hashCode() = -1626174665 = 0x9F128B37; & 0xAAAAAA = 0x028A22.
        assert_eq!(field("unspecified").color(), 0xFF46_CE66);
        assert_eq!(multiply(0xFF66_44CC, 0xFF80_8080), 0xFF33_2266);
    }

    /// A chart that collects without spans recorded by anything else.
    fn open_chart() -> ProfilerChart {
        let mut chart = ProfilerChart::default();
        let mut overlay = false;
        chart.toggle(&mut overlay);
        assert!(overlay && chart.shown);
        chart
    }

    #[test]
    fn number_keys_open_sections_and_zero_goes_back() {
        std::thread::spawn(|| {
            let mut chart = open_chart();
            let frame = |chart: &mut ProfilerChart| {
                let spans = profile_spans();
                chart.frame(true, Duration::from_millis(20), &spans);
            };
            frame(&mut chart);
            // The first frame recorded no spans: nothing to open yet.
            assert!(chart.results().is_none());
            chart.key_press(1);
            assert!(chart.path.is_empty());
            frame(&mut chart);
            // [1] tick, [2] unspecified, [3] renderer.
            chart.key_press(2);
            assert!(chart.path.is_empty(), "unspecified does not open");
            chart.key_press(9);
            assert!(chart.path.is_empty(), "no ninth section");
            chart.key_press(1);
            assert_eq!(chart.path, ["tick"]);
            chart.key_press(1);
            assert_eq!(chart.path, ["tick", "tick_mobs"]);
            chart.key_press(0);
            chart.key_press(0);
            chart.key_press(0);
            assert!(chart.path.is_empty(), "never above root");
        })
        .join()
        .unwrap();
    }

    fn profile_spans() -> Vec<Span> {
        vec![
            span("tick_mobs", 6.0, 1),
            span("tick_items", 1.0, 1),
            span("tick", 10.0, 0),
            span("renderer", 5.0, 0),
        ]
    }

    #[test]
    fn spans_are_recorded_only_while_the_chart_collects() {
        std::thread::spawn(|| {
            let mut chart = open_chart();
            assert!(!spans::recording_here());
            chart.frame(true, Duration::from_millis(20), &[]);
            assert!(spans::recording_here(), "the chart turns them on");
            chart.frame(true, Duration::from_millis(20), &profile_spans());
            assert!(chart.results().is_some());
            // The overlay hides: the profile goes and so do the spans.
            chart.frame(false, Duration::from_millis(20), &[]);
            assert!(!spans::recording_here());
            assert!(chart.results().is_none());
            // A capture that asks for spans while the chart is open keeps them when it closes.
            chart.frame(true, Duration::from_millis(20), &profile_spans());
            spans::record_here(true);
            chart.frame(true, Duration::from_millis(20), &profile_spans());
            chart.toggle(&mut true);
            assert!(!chart.shown);
            assert!(
                chart.results().is_none(),
                "hidden at once, before the frame ends"
            );
            chart.frame(true, Duration::from_millis(20), &[]);
            assert!(spans::recording_here());
            spans::record_here(false);
            assert!(!spans::recording_here());
        })
        .join()
        .unwrap();
    }

    #[test]
    fn the_toggle_shows_the_overlay_and_hides_the_chart_only_with_it_open() {
        let mut chart = ProfilerChart::default();
        let mut overlay = true;
        chart.toggle(&mut overlay);
        assert!(chart.shown);
        chart.toggle(&mut overlay);
        assert!(!chart.shown && overlay);
        // With the overlay hidden, the key brings both back.
        chart.shown = true;
        overlay = false;
        chart.toggle(&mut overlay);
        assert!(chart.shown && overlay);
    }

    #[test]
    fn the_rim_hangs_under_the_front_half_only() {
        let full = [ResultField {
            name: Cow::Borrowed("a"),
            percentage: 100.0,
            global_percentage: 100.0,
        }];
        let tris = pie(&full, 0.0, 0.0);
        // 26 fan triangles (100 / 4 + 1 steps), then two per front step.
        let (fan, rim) = tris.split_at(26);
        assert!(fan.iter().all(|t| t[0].pos == [0.0, 0.0]));
        assert!(!rim.is_empty() && rim.len() % 2 == 0);
        let lowest = tris
            .iter()
            .flatten()
            .map(|v| v.pos[1])
            .fold(f32::MIN, f32::max);
        let highest = tris
            .iter()
            .flatten()
            .map(|v| v.pos[1])
            .fold(f32::MAX, f32::min);
        assert!((lowest - (52.5 + THICKNESS)).abs() < 0.01, "{lowest}");
        assert!((highest + 52.5).abs() < 0.01, "{highest}");
        let shade = multiply(full[0].color(), 0xFF80_8080);
        assert!(rim.iter().flatten().all(|v| v.argb == shade));
    }
}
