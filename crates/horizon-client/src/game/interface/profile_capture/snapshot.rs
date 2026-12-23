//! A capture's memory snapshots, taken over several frames so none of them waits for the server thread.
use super::{Game, MEMORY_EVERY_S, MemoryPart};
use horizon_perf_format::v1::{BenchResult, StopReason};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

/// How long a memory snapshot waits for the server thread's part before going without it.
pub(super) const MEMORY_ANSWER_WAIT: Duration = Duration::from_secs(2);

/// A memory snapshot waiting, over later frames, for the server thread's part.
pub(super) struct MemoryPending {
    pub(super) label: String,
    /// When it was asked for, the snapshot's time.
    pub(super) t: f64,
    pub(super) answer: Option<Receiver<MemoryPart>>,
    pub(super) since: Instant,
    /// The stop that takes place once this snapshot, and the stop's own, are written.
    pub(super) stop: Option<(StopReason, Vec<BenchResult>)>,
}

impl Game<'_> {
    pub(super) fn write_memory_snapshot(
        &mut self,
        t: f64,
        label: &str,
        server: Option<MemoryPart>,
    ) {
        let rows = horizon_client::spans::time("perf_memory", || self.capture_memory_rows(server));
        self.profile.perf.memory_snapshot(t, label, &rows);
    }

    /// Asks for a snapshot's server part; [`Game::poll_memory_snapshot`] writes it once it arrives.
    pub(super) fn ask_memory_snapshot(
        &mut self,
        label: &str,
        stop: Option<(StopReason, Vec<BenchResult>)>,
    ) {
        let answer = if self.export_server_calls_blocked() {
            None
        } else {
            self.ask_server_side()
        };
        self.profile.memory_pending = Some(MemoryPending {
            label: label.to_owned(),
            t: self.profile.perf.now(),
            answer,
            since: Instant::now(),
            stop,
        });
    }

    /// Writes the waiting snapshot once the server thread answered, then stops the capture if it asked for that.
    pub(super) fn finish_memory_snapshot(&mut self) {
        let Some(pending) = &self.profile.memory_pending else {
            return;
        };
        let server = match pending.answer.as_ref().map(Receiver::try_recv) {
            Some(Ok(server)) => Some(server),
            Some(Err(TryRecvError::Empty)) if pending.since.elapsed() < MEMORY_ANSWER_WAIT => {
                return;
            }
            _ => None,
        };
        let Some(pending) = self.profile.memory_pending.take() else {
            return;
        };
        self.write_memory_snapshot(pending.t, &pending.label, server);
        let Some((reason, bench)) = pending.stop else {
            return;
        };
        if pending.label != "stop" {
            return self.ask_memory_snapshot("stop", Some((reason, bench)));
        }
        if let Err(e) = self.end_capture(reason, bench) {
            log::warn!("Horizon: the capture did not stop: {e}");
        }
    }

    /// A capture's memory snapshots: one as it starts, then every `MEMORY_EVERY_S`.
    pub(super) fn poll_memory_snapshot(&mut self) {
        if !self.profile.perf.capturing() {
            self.profile.memory_due = None;
            self.profile.memory_pending = None;
            return;
        }
        if self.profile.memory_pending.is_some() {
            return self.finish_memory_snapshot();
        }
        if self.export_server_calls_blocked() {
            return;
        }
        let now = self.profile.perf.now();
        match self.profile.memory_due {
            None => {
                self.ask_memory_snapshot("start", None);
                self.profile.memory_due = Some((now + MEMORY_EVERY_S, 0));
            }
            Some((due, taken)) if now >= due => {
                let taken = taken + 1;
                let label = format!("{}s", u64::from(taken) * MEMORY_EVERY_S as u64);
                self.ask_memory_snapshot(&label, None);
                self.profile.memory_due = Some((due + MEMORY_EVERY_S, taken));
            }
            Some(_) => {}
        }
    }
}
