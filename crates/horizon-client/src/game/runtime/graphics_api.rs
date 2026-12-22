//! The window client's side of `gfx::api_trial`: a graphics API the player has not confirmed.
use super::*;
use horizon_client::gfx::api_trial::{self, Start, Trial};
use horizon_client::graphics::GraphicsApi;

/// At the start, before the renderer and before `startedCleanly` is cleared: an API that was asked about and never confirmed is taken
/// back, in memory and in both settings files.
pub(crate) fn try_chosen(dir: &std::path::Path, settings: &mut Settings) {
    let picked_elsewhere = GraphicsApi::from_env().is_some()
        || std::env::var_os("WGPU_BACKEND").is_some()
        || settings.horizon.watchdog_api.is_some();
    if picked_elsewhere || GraphicsApi::choices().len() == 1 {
        return;
    }
    let last_finished = !matches!(
        settings.file.get("startedCleanly"),
        Some(horizon_client::options_file::V::Bool(false))
    );
    let start = api_trial::start(dir, settings.horizon.api, last_finished);
    if let Start::Reverted(Trial { tried, previous }) = start {
        log::warn!(
            "Horizon renderer: {} was not confirmed to show a picture last time; going back to {}",
            tried.label(),
            previous.label()
        );
        settings.horizon.api = previous;
        settings.startup_api = previous;
        settings.save(&Game::options_path());
    }
    api_trial::announce(start);
}

impl Game<'_> {
    /// Once the title is up: asks about the API on trial, or says one was taken back.
    pub(crate) fn show_graphics_api_notice(&mut self) {
        // Behind the Options a failed resource pack opens at the start, the countdown would
        // run unseen: it waits until they close.
        if self.screen == Screen::Options {
            return;
        }
        let Some(start) = api_trial::take_notice() else {
            return;
        };
        let (trial, reverted) = match start {
            Start::Settled => return,
            Start::Ask(trial) => (trial, false),
            Start::Reverted(trial) => (trial, true),
        };
        // The chosen API gave no GPU and another draws: there is nothing to confirm.
        if !reverted
            && !self
                .renderer
                .as_ref()
                .is_some_and(|r| r.runs_api(trial.tried))
        {
            if let Some(dir) = Self::options_path().parent() {
                api_trial::settle(dir, trial.previous);
            }
            return;
        }
        if let Some(title) = &mut self.title {
            title.show_graphics_api(trial.tried.label(), trial.previous.label(), reverted);
        }
    }

    /// While the screen is up, a world asked for at the start waits.
    pub(crate) fn graphics_api_shown(&self) -> bool {
        self.title
            .as_ref()
            .is_some_and(|title| title.graphics_api_shown())
    }

    /// Takes the player's answer: Keep confirms the API; Go Back writes the previous one for
    /// the next start.
    pub(crate) fn answer_graphics_api(&mut self) {
        self.show_graphics_api_notice();
        let Some(title) = &mut self.title else {
            return;
        };
        title.expire_graphics_api();
        let Some(keep) = title.graphics_api_answer.take() else {
            return;
        };
        let options = Self::options_path();
        let Some(dir) = options.parent() else {
            return;
        };
        let (accepted, trying) = api_trial::read(dir);
        let Some(tried) = trying else {
            return;
        };
        if keep {
            api_trial::settle(dir, tried);
        } else {
            api_trial::settle(dir, accepted);
            self.settings.horizon.api = accepted;
            self.settings.save(&options);
        }
    }
}
