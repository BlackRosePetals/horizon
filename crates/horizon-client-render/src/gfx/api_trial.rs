//! A newly picked graphics API counts only once the player has said its picture shows (#11686):
//! a window can stay black while the game believes it presents frames. The first window start on
//! another API than the confirmed one notes it in [`FILE`] and asks; a next start that still finds
//! the note goes back. Never asked about: Automatic; the API already set when there is no [`FILE`]
//! yet; and one set after a start that never finished loading, which is how the launcher switches
//! APIs after a crash (going back would crash and switch again, for ever). Offscreen, scripted,
//! server and split-screen guest starts neither ask nor revert, and neither do starts whose API an
//! environment variable or a watchdog hold picked.
use crate::graphics::GraphicsApi;
use std::path::Path;

/// Beside `horizon-graphics.txt`: `accepted:<api>`, and `trying:<api>` while one is unconfirmed.
pub const FILE: &str = "horizon-graphics-api.txt";

/// An unconfirmed API and the one to go back to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trial {
    pub tried: GraphicsApi,
    pub previous: GraphicsApi,
}

/// What a start does with the player's chosen API.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// Nothing to confirm.
    Settled,
    /// Run it and ask the player.
    Ask(Trial),
    /// It was asked about and never confirmed: run `previous` and say so.
    Reverted(Trial),
}

/// The start's outcome, for the title screen to show once the game has loaded.
static NOTICE: std::sync::Mutex<Option<Start>> = std::sync::Mutex::new(None);

pub fn announce(start: Start) {
    if let Ok(mut notice) = NOTICE.lock() {
        *notice = Some(start);
    }
}

pub fn take_notice() -> Option<Start> {
    NOTICE.lock().ok()?.take()
}

/// The confirmed API and the one on trial.
pub fn read(dir: &Path) -> (GraphicsApi, Option<GraphicsApi>) {
    let text = std::fs::read_to_string(dir.join(FILE)).unwrap_or_default();
    let field = |key: &str| {
        text.lines()
            .find_map(|line| GraphicsApi::from_name(line.strip_prefix(key)?))
    };
    (field("accepted:").unwrap_or_default(), field("trying:"))
}

fn write(dir: &Path, accepted: GraphicsApi, trying: Option<GraphicsApi>) -> std::io::Result<()> {
    let mut text = format!("accepted:{}\n", accepted.name());
    if let Some(api) = trying {
        text += &format!("trying:{}\n", api.name());
    }
    std::fs::write(dir.join(FILE), text)
}

/// Takes `chosen`, the API the settings in `dir` ask for, into this start. `last_finished`:
/// the previous start finished loading (options.txt `startedCleanly`).
pub fn start(dir: &Path, chosen: GraphicsApi, last_finished: bool) -> Start {
    let (accepted, trying) = read(dir);
    let trial = Trial {
        tried: chosen,
        previous: accepted,
    };
    let unrecorded = !dir.join(FILE).exists();
    // A trial that crashed or hung goes back too, so it is looked at before `last_finished`.
    let on_trial = chosen != accepted && trying == Some(chosen);
    if unrecorded
        || chosen == GraphicsApi::Auto
        || chosen == accepted
        || (!on_trial && !last_finished)
    {
        if unrecorded || chosen != accepted || trying.is_some() {
            settle(dir, chosen);
        }
        Start::Settled
    } else if on_trial {
        settle(dir, accepted);
        Start::Reverted(trial)
    } else if write(dir, accepted, Some(chosen)).is_ok() {
        Start::Ask(trial)
    } else {
        // A folder that can't be written would be asked about at every start.
        Start::Settled
    }
}

/// `accepted` is the confirmed API and nothing is on trial: the player chose Keep, or went back.
pub fn settle(dir: &Path, accepted: GraphicsApi) {
    if let Err(e) = write(dir, accepted, None) {
        log::warn!("Horizon renderer: {FILE} can't be written ({e})");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("horizon-api-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn an_unconfirmed_graphics_api_goes_back_at_the_next_start() {
        let dir = folder("trial");
        let (auto, gl, vk) = (GraphicsApi::Auto, GraphicsApi::OpenGl, GraphicsApi::Vulkan);
        let trial = |tried, previous| Trial { tried, previous };
        assert_eq!(start(&dir, auto, true), Start::Settled);
        // Asked once; closed without an answer: the next start goes back.
        assert_eq!(start(&dir, gl, true), Start::Ask(trial(gl, auto)));
        assert_eq!(start(&dir, gl, true), Start::Reverted(trial(gl, auto)));
        // Chosen again, it is asked about again; kept, it stays.
        assert_eq!(start(&dir, gl, true), Start::Ask(trial(gl, auto)));
        settle(&dir, gl);
        assert_eq!(start(&dir, gl, true), Start::Settled);
        // The next one goes back to the confirmed one, not to Automatic, also when it hung
        // while loading.
        assert_eq!(start(&dir, vk, true), Start::Ask(trial(vk, gl)));
        assert_eq!(start(&dir, vk, false), Start::Reverted(trial(vk, gl)));
        // Automatic is never asked about, and becomes what to go back to.
        assert_eq!(start(&dir, auto, true), Start::Settled);
        assert_eq!(start(&dir, gl, true), Start::Ask(trial(gl, auto)));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_api_already_set_is_not_asked_about() {
        let dir = folder("existing");
        let gl = GraphicsApi::OpenGl;
        assert_eq!(start(&dir, gl, true), Start::Settled);
        assert_eq!(start(&dir, gl, true), Start::Settled);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_switch_after_a_crash_is_never_taken_back() {
        let dir = folder("crash");
        let (auto, dx12) = (GraphicsApi::Auto, GraphicsApi::Dx12);
        // Automatic crashes at the renderer's start; the launcher writes DirectX 12.
        assert_eq!(start(&dir, auto, true), Start::Settled);
        assert_eq!(start(&dir, dx12, false), Start::Settled);
        // Nobody answered anything, and every later start stays on it: no way back to the crash.
        assert_eq!(start(&dir, dx12, true), Start::Settled);
        assert_eq!(start(&dir, dx12, true), Start::Settled);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
