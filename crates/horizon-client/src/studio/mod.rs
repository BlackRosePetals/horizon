//! Replay recording and playback: the session's packets recorded as `.mcpr` and played back
//! through the client. This is platform (docs/layers.md, "Replays"); the replay editor is the
//! Replay Studio mod, on the mod API built on it.

pub mod configuration;
pub mod entity_mirror;
pub mod mcpr;
pub mod recorder;
pub mod replay;
pub mod snapshot;
pub mod spline;

pub use mcpr::{
    McprReader, McprWriter, Metadata, RecoveryReport, TimestampedPacket, recover_crashed_recordings,
};
pub use recorder::{RecorderStatus, StudioRecorder, generate_recording_filename};
pub use replay::ReplayDriver;
pub use spline::{CameraKeyframe, CameraTrack, EvaluatedPose};
