//! The question after a start on a graphics API the player has not confirmed yet
//! (`gfx::api_trial`), and the notice after one was taken back. Both close by themselves, so an
//! unattended start goes on; a question that closed unanswered counts as not confirmed.
use super::*;
use std::time::{Duration, Instant};

/// How long either screen stays.
const SHOWN: Duration = Duration::from_secs(30);
/// The ids of the screen's buttons.
const KEEP: u8 = 108;
const GO_BACK: u8 = 109;
const OK: u8 = 110;

#[derive(Clone, Debug)]
pub struct Prompt {
    /// The API on trial and the one to go back to, as their labels.
    tried: &'static str,
    previous: &'static str,
    /// The notice that it was taken back, not the question.
    reverted: bool,
    until: Instant,
    /// The screen this one opened over.
    then: Box<Mode>,
}

impl Prompt {
    fn heading(&self) -> String {
        if self.reverted {
            lang::tr("horizon.graphics_api.reverted_title", &[&self.previous])
        } else {
            lang::tr("horizon.graphics_api.ask_title", &[&self.tried])
        }
    }
    fn message(&self) -> String {
        if self.reverted {
            lang::tr(
                "horizon.graphics_api.reverted_message",
                &[&self.tried, &self.previous, &self.tried],
            )
        } else {
            lang::tr("horizon.graphics_api.ask_message", &[&self.previous])
        }
    }
    /// The message's lines, and two more for the countdown below them.
    pub(super) fn lines(&self, atlas: &HudAtlas, w: f32) -> (Vec<String>, usize) {
        let lines = wrapped(atlas, &self.message(), (w - 50.0).min(300.0));
        let count = lines.len() + 2;
        (lines, count)
    }
    fn seconds_left(&self) -> u64 {
        self.until
            .saturating_duration_since(Instant::now())
            .as_secs_f32()
            .ceil() as u64
    }
}

pub(super) fn screen_info(prompt: &Prompt) -> crate::widgets::ScreenInfo {
    crate::widgets::ScreenInfo::new(
        "graphics_api",
        crate::widgets::join_for_narration(&[&prompt.heading(), &prompt.message()]),
    )
}

impl Title {
    /// Opens the question (or, `reverted`, the notice) over the current screen.
    pub fn show_graphics_api(
        &mut self,
        tried: &'static str,
        previous: &'static str,
        reverted: bool,
    ) {
        let then = Box::new(self.mode.clone());
        self.set_mode(Mode::GraphicsApi(Prompt {
            tried,
            previous,
            reverted,
            until: Instant::now() + SHOWN,
            then,
        }));
    }

    pub fn graphics_api_shown(&self) -> bool {
        matches!(self.mode, Mode::GraphicsApi(_))
    }

    /// Closes a screen whose time has run out, unanswered.
    pub fn expire_graphics_api(&mut self) {
        if matches!(&self.mode, Mode::GraphicsApi(p) if p.seconds_left() == 0) {
            self.close_graphics_api(None);
        }
    }

    /// Escape: the notice closes; the question's answer is to go back.
    pub(super) fn escape_graphics_api(&mut self) {
        if let Mode::GraphicsApi(prompt) = &self.mode {
            self.close_graphics_api((!prompt.reverted).then_some(false));
        }
    }

    pub(super) fn click_graphics_api(&mut self, id: u8) {
        match id {
            KEEP => self.close_graphics_api(Some(true)),
            GO_BACK => self.close_graphics_api(Some(false)),
            OK => self.close_graphics_api(None),
            _ => {}
        }
    }

    fn close_graphics_api(&mut self, answer: Option<bool>) {
        let Mode::GraphicsApi(prompt) = &self.mode else {
            return;
        };
        let then = (*prompt.then).clone();
        self.graphics_api_answer = answer;
        self.set_mode(then);
    }

    pub(super) fn draw_graphics_api(
        &self,
        atlas: &HudAtlas,
        batch: &mut HudBatch,
        (w, h): (f32, f32),
        prompt: &Prompt,
    ) {
        let (lines, count) = prompt.lines(atlas, w);
        self.message_lines.set(count);
        let top = confirm_top(h, count);
        centered(atlas, batch, &prompt.heading(), top, u32::MAX);
        for (i, line) in lines.iter().enumerate() {
            centered(atlas, batch, line, top + 17.0 + i as f32 * 9.0, u32::MAX);
        }
        let countdown = lang::tr("horizon.graphics_api.closes_in", &[&prompt.seconds_left()]);
        let y = top + 17.0 + (lines.len() + 1) as f32 * 9.0;
        centered(atlas, batch, &countdown, y, rgba(160, 160, 160, 255));
    }

    pub(super) fn graphics_api_buttons(&self, w: f32, h: f32, prompt: &Prompt) -> Vec<Button> {
        let y =
            confirm_top(h, self.message_lines.get()) + 41.0 + self.message_lines.get() as f32 * 9.0;
        let cx = (w / 2.0).floor();
        let button = |x: f32, label: String, id: u8| Button {
            x,
            y,
            w: 150.0,
            label,
            label_key: None,
            enabled: true,
            id,
            agent_id: None,
            icon: None,
            trailing: None,
            action: None,
        };
        if prompt.reverted {
            vec![button(cx - 75.0, lang::get("gui.ok"), OK)]
        } else {
            vec![
                button(
                    cx - 152.0,
                    lang::tr("horizon.graphics_api.keep", &[&prompt.tried]),
                    KEEP,
                ),
                button(
                    cx + 2.0,
                    lang::tr("horizon.graphics_api.go_back", &[&prompt.previous]),
                    GO_BACK,
                ),
            ]
        }
    }
}
