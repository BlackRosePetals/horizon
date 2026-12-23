//! One physical connection's ordered receiving turns, including the main roots in flight.
//!
//! Everything starts in the order received. Main roots follow each other into the main queue
//! without waiting, since that queue keeps their order: when each waited for the one before it, a
//! connection got about one a tick through, and a mod that sends one each tick piled them up until
//! the ingress budget refused the next and closed the connection. A handler on the network thread
//! runs once everything before it has been handed over, not run, as NeoForge's does. While
//! something waits here, the player's own packets wait behind it.
use super::Connection;
use crate::{lan::NetEvent, net::ingress::Prepared, raw_payloads::Incoming};
use std::sync::atomic::Ordering;
use std::{
    collections::VecDeque,
    sync::{Arc, Weak},
    time::Duration,
};

/// What waits for its receiving turn.
pub(in crate::raw_payloads) enum Waiting {
    Payload(Incoming),
    /// A packet of the player's received behind a waiting payload, its place in the game's queue
    /// already reserved: what it decoded to is charged while it waits, too.
    Packet(Prepared<NetEvent>),
}

#[derive(Default)]
pub(super) struct PayloadQueue {
    pending: VecDeque<Waiting>,
    /// A network handler has the turn.
    network: bool,
    /// The main roots handed over and not finished, and the bytes they own.
    main: usize,
    main_bytes: usize,
    /// The limits on main roots are off (`lift_main_limit`).
    unlimited: bool,
    busy: Option<mod_api::PayloadBusy>,
}

/// The main roots one connection may have handed over at once, and the bytes they may own (a
/// single one may own more). The rest wait here, in order, on their own ingress credit: one player
/// cannot fill the main queue all of them share. The hub takes from that queue once a tick, so
/// this is also the most of one player's payloads a tick runs.
const MAIN_ROOTS: usize = 64;
const MAIN_BYTES: usize = 256 << 10;

/// Finishing or cancelling a root releases the next receiving turn, never invokes it.
pub(in crate::raw_payloads) struct PayloadTurn {
    connection: Weak<Connection>,
    /// A main root's, which owns `bytes`, or a network handler's.
    main: bool,
    /// Within the connection's 16 MiB; `Incoming` stays small.
    bytes: u32,
    deferred: bool,
}
impl PayloadTurn {
    pub(in crate::raw_payloads) fn busy(&self, holder: &mod_api::PayloadBusy) {
        if let Some(connection) = self.connection.upgrade() {
            connection.payloads.lock().unwrap().busy = Some(holder.clone());
        }
    }
}
impl Drop for PayloadTurn {
    fn drop(&mut self) {
        if let Some(connection) = self.connection.upgrade() {
            let mut queue = connection.payloads.lock().unwrap();
            if self.main {
                queue.main -= 1;
                queue.main_bytes -= self.bytes as usize;
            } else {
                queue.network = false;
            }
            if !self.deferred {
                queue.busy = None;
            }
            drop(queue);
            connection.payload_ready.notify_all();
        }
    }
}

impl Connection {
    /// An idle modded connection's maintenance turn only reads this flag.
    pub fn payloads_pending(&self) -> bool {
        self.payload_pending.load(Ordering::Acquire)
    }

    pub(in crate::raw_payloads) fn queue_payload(
        self: &Arc<Self>,
        mut incoming: Incoming,
    ) -> Option<Incoming> {
        let mut queue = self.payloads.lock().unwrap();
        if !queue.pending.is_empty() || !queue.starts(&incoming) {
            queue.pending.push_back(Waiting::Payload(incoming));
            self.payload_pending.store(true, Ordering::Release);
            return None;
        }
        // The normal, uncontended path needs no queue allocation.
        queue.start(self, &mut incoming);
        Some(incoming)
    }

    /// Keep a play packet behind the payloads received before it; given back when none waits.
    pub(crate) fn queue_packet(&self, packet: Prepared<NetEvent>) -> Option<Prepared<NetEvent>> {
        let mut queue = self.payloads.lock().unwrap();
        if queue.pending.is_empty() {
            return Some(packet);
        }
        queue.pending.push_back(Waiting::Packet(packet));
        None
    }

    /// Hand over main roots past the limits, or no longer. A live export's next tick waits until
    /// everything sent before its fence is with the game, so nothing may wait for a tick then.
    pub(crate) fn lift_main_limit(&self, lift: bool) {
        self.payloads.lock().unwrap().unlimited = lift;
    }

    pub(in crate::raw_payloads) fn next_waiting(self: &Arc<Self>) -> Option<Waiting> {
        let mut queue = self.payloads.lock().unwrap();
        if let Waiting::Payload(incoming) = queue.pending.front()?
            && !queue.starts(incoming)
        {
            return None;
        }
        let mut next = queue.pending.pop_front()?;
        self.payload_pending
            .store(!queue.pending.is_empty(), Ordering::Release);
        if let Waiting::Payload(incoming) = &mut next {
            queue.start(self, incoming);
        }
        Some(next)
    }

    pub(in crate::raw_payloads) fn defer_payload(&self, mut incoming: Incoming) {
        let mut turn = incoming.turn.take();
        if let Some(turn) = turn.as_mut() {
            turn.deferred = true;
        }
        let mut queue = self.payloads.lock().unwrap();
        queue.pending.push_front(Waiting::Payload(incoming));
        self.payload_pending.store(true, Ordering::Release);
        drop(queue);
        drop(turn);
    }

    pub(in crate::raw_payloads) fn wait_payloads(&self) -> bool {
        let queue = self.payloads.lock().unwrap();
        if queue.pending.is_empty() && !queue.network && queue.main == 0 {
            return false;
        }
        // Busy guest calls do not notify a connection on exit. This bounded
        // wake belongs to its existing receiver, not to a detached retry task.
        drop(
            self.payload_ready
                .wait_timeout(queue, Duration::from_millis(1))
                .unwrap(),
        );
        true
    }

    pub(in crate::raw_payloads) fn busy_holder(&self) -> Option<mod_api::PayloadBusy> {
        self.payloads.lock().unwrap().busy.clone()
    }

    pub(super) fn clear_payloads(&self) {
        let mut queue = self.payloads.lock().unwrap();
        let pending = std::mem::take(&mut queue.pending);
        self.payload_pending.store(false, Ordering::Release);
        queue.busy = None;
        drop(queue);
        self.payload_ready.notify_all();
        // Opaque guest work must never be destroyed under the queue mutex.
        drop(pending);
    }
}

impl PayloadQueue {
    /// Whether a root may start now, everything received before it having started.
    fn starts(&self, incoming: &Incoming) -> bool {
        !self.network
            && (self.main == 0
                || self.unlimited
                || !incoming.runs_on_main()
                || (self.main < MAIN_ROOTS
                    && self.main_bytes + incoming.lease.owned_bytes <= MAIN_BYTES))
    }
    fn start(&mut self, connection: &Arc<Connection>, incoming: &mut Incoming) {
        let main = incoming.runs_on_main();
        let bytes = u32::try_from(incoming.lease.owned_bytes).expect("within the ingress budget");
        if main {
            self.main += 1;
            self.main_bytes += bytes as usize;
        } else {
            self.network = true;
        }
        incoming.turn = Some(PayloadTurn {
            connection: Arc::downgrade(connection),
            main,
            bytes,
            deferred: false,
        });
    }
}
