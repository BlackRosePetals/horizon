//! A client mod listing the saved recordings and opening their folder (#19245), by the ids
//! `replay_open` takes.
use super::Game;
use super::native_replay::recording_path;
use mod_api::RecordingInfo;
use std::io::Read;
use std::path::Path;

/// What a recordings list shows of an archive's `metaData.json`: every field optional, so an
/// archive another tool wrote still lists.
#[derive(Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecordingMetadata {
    #[serde(default)]
    server_name: String,
    #[serde(default)]
    singleplayer: bool,
    #[serde(default)]
    duration: u32,
    #[serde(default)]
    date: u64,
    #[serde(default)]
    mcversion: String,
}

/// The metadata of the `.mcpr` archive at `path`, read without its packet stream.
fn read_metadata(path: &Path) -> Option<RecordingMetadata> {
    let file = std::fs::File::open(path).ok()?;
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let meta_file = archive.by_name("metaData.json").ok()?;
    // A real metadata file is a few hundred bytes: read one byte past the cap and treat an
    // entry over it as unreadable instead of loading it whole.
    const MAX_METADATA_BYTES: u64 = 1024 * 1024;
    let mut meta_bytes = Vec::new();
    meta_file
        .take(MAX_METADATA_BYTES + 1)
        .read_to_end(&mut meta_bytes)
        .ok()?;
    if meta_bytes.len() as u64 > MAX_METADATA_BYTES {
        return None;
    }
    serde_json::from_slice(&meta_bytes).ok()
}

/// The recordings in `dir`, newest first (by date, then id): every regular `.mcpr` file directly
/// in it whose name is a recording id, which `recording_path` decides as `replay_open` does (a
/// link, another kind of file, a name no id can hold, or a `dir` that is itself a link, lists
/// nothing). An archive whose metadata can't be read is listed with what the file says: its size
/// and last change.
pub(super) fn list_recordings(dir: &Path) -> Vec<RecordingInfo> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(id) = file_name
            .to_str()
            .and_then(|name| name.strip_suffix(".mcpr"))
        else {
            continue;
        };
        let Ok(path) = recording_path(dir, id) else {
            continue;
        };
        let Ok(file) = std::fs::metadata(&path) else {
            continue;
        };
        let (duration_ms, date, server, version, singleplayer) = match read_metadata(&path) {
            Some(meta) => (
                meta.duration,
                meta.date,
                meta.server_name,
                meta.mcversion,
                meta.singleplayer,
            ),
            None => {
                let changed = file
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |since| {
                        u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
                    });
                (0, changed, String::new(), String::new(), false)
            }
        };
        found.push(mod_api::__private::built::recording_info(
            id.to_owned(),
            id.to_owned(),
            duration_ms,
            [file.len(), date],
            [server, version],
            singleplayer,
        ));
    }
    found.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.id.cmp(&b.id)));
    found
}

impl Game<'_> {
    /// The saved recordings, for a client mod.
    pub(super) fn recordings(&self) -> Vec<RecordingInfo> {
        list_recordings(&self.recordings_dir())
    }

    /// Opens the recordings folder in the file manager, creating it first, as the browser's
    /// button does; whether the desktop took it.
    pub(super) fn open_recordings_folder(&mut self) -> bool {
        let dir = self.recordings_dir();
        if let Err(error) = std::fs::create_dir_all(&dir) {
            log::warn!("A mod could not create the recordings folder: {error}");
            return false;
        }
        match horizon_client::desktop::open_path(&dir) {
            Ok(()) => true,
            Err(error) => {
                log::warn!("A mod could not open {}: {error}", dir.display());
                false
            }
        }
    }
}
