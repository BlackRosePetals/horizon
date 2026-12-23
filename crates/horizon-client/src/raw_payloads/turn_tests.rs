//! Main roots follow each other into the main queue; the order of everything received stays.
use super::*;
use crate::{
    lan::{NetEvent, PlayerSender},
    net::ingress::{Consumer, Producer},
};
use mod_api::{
    HandlerThread, Hooks, IPayloadContext, IPayloadHandler, ModEntry, PayloadBytes, Registrar,
};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

const MAIN: &str = "turn_probe:main";
const NETWORK: &str = "turn_probe:network";
/// What a connection may have under way at once, as the design document says.
const ROOTS: usize = 64;
const BYTES: usize = 256 << 10;

/// The network handler's calls: what it was sent.
#[derive(Default)]
struct Probe {
    calls: Mutex<Vec<u8>>,
    busy: AtomicBool,
}
impl IPayloadHandler for Probe {
    fn handle(
        &self,
        bytes: PayloadBytes,
        _: &mut dyn IPayloadContext,
    ) -> Result<(), mod_api::PayloadHandleError> {
        if self.busy.load(Ordering::Relaxed) {
            return Err(mod_api::PayloadHandleError::Busy {
                payload: bytes,
                holder: mod_api::PayloadBusy::new("m".into(), "e".into(), "t".into(), 1),
            });
        }
        self.calls.lock().unwrap().push(bytes.0[0]);
        Ok(())
    }
}
struct Registration(Arc<Probe>);
#[mod_api::__subscriptions]
impl Hooks for Registration {
    fn register(&self, registrar: &mut dyn Registrar, _: &mod_api::RegistrationContext) {
        let mut handlers = registrar.payload_handlers();
        let view = handlers.registrar("1");
        view.executes_on(HandlerThread::Main)
            .play_to_server(PayloadId(MAIN.into()), self.0.clone());
        view.executes_on(HandlerThread::Network)
            .play_to_server(PayloadId(NETWORK.into()), self.0.clone());
    }
}

struct Peer {
    transport: Arc<Transport>,
    endpoint: Endpoint,
    network: Arc<Probe>,
    events: Producer<NetEvent>,
    main: Consumer<NetEvent>,
}
impl Peer {
    fn queue(&self) -> MainQueue {
        MainQueue::Server {
            events: self.events.clone(),
            endpoint: self.endpoint.clone(),
            conn: Some(1),
        }
    }
    fn incoming(&self, channel: &str, byte: u8) -> Result<Incoming, mod_api::PayloadSendError> {
        self.sized(channel, vec![byte])
    }
    fn sized(&self, channel: &str, data: Vec<u8>) -> Result<Incoming, mod_api::PayloadSendError> {
        Incoming::new(
            &self.transport,
            negotiation::Phase::Play,
            horizon_protocol::packets::custom_payload::CustomPayload {
                channel: channel.into(),
                data,
            },
        )
    }
    fn receive(&self, channel: &str, byte: u8) {
        dispatch(
            self.incoming(channel, byte).unwrap(),
            self.endpoint.clone(),
            self.queue(),
        );
    }
    /// What has reached the main queue, in order. Dropping one is the main thread finishing it.
    fn reached(&self) -> Vec<(u8, NetEvent)> {
        std::iter::from_fn(|| self.main.try_recv_owned().ok())
            .map(|receipt| {
                let event = receipt.into_parts().0;
                let NetEvent::RawPayload(delivery) = &event else {
                    panic!("not a payload");
                };
                let Body::Payload(bytes) = &delivery.incoming.body else {
                    panic!("not a message");
                };
                (bytes.0[0], event)
            })
            .collect()
    }
    /// The network thread's maintenance turn.
    fn sweep(&self) {
        dispatch_pending(&self.endpoint, &self.queue());
    }
    fn network(&self) -> Vec<u8> {
        self.network.calls.lock().unwrap().clone()
    }
}
fn bytes(reached: &[(u8, NetEvent)]) -> Vec<u8> {
    reached.iter().map(|(byte, _)| *byte).collect()
}
fn with_peer(run: impl FnOnce(Peer)) {
    let network = Arc::new(Probe::default());
    mod_platform::testing::with_mods(
        vec![ModEntry::new(
            "turn_probe",
            Box::new(Registration(network.clone())),
        )]
        .into(),
        || {
            mod_platform::__private::part_tests::install_parts_fixture(mod_api::__private::mods())
                .unwrap();
            let transport = Transport::capture(Side::Server).unwrap();
            transport
                .accept(transport.local.manifest.entries())
                .unwrap();
            transport.finish_configuration().unwrap();
            let (sender, _) = PlayerSender::payload_executor_test_sender(transport.clone());
            let (events, main) = crate::lan::event_channel();
            run(Peer {
                transport,
                endpoint: Endpoint::server(sender),
                network,
                events,
                main,
            });
        },
    );
}

#[test]
fn main_messages_do_not_wait_for_the_tick_to_finish_the_one_before() {
    with_peer(|peer| {
        (0..20).for_each(|n| peer.receive(MAIN, n));
        assert_eq!(bytes(&peer.reached()), Vec::from_iter(0..20));
    });
}

/// As in NeoForge: it runs when it is received, whether or not the tick got to the main messages.
#[test]
fn a_network_handler_does_not_wait_for_the_tick() {
    with_peer(|peer| {
        for (channel, byte) in [(MAIN, 1), (MAIN, 2), (NETWORK, 3), (MAIN, 4), (NETWORK, 5)] {
            peer.receive(channel, byte);
        }
        assert_eq!(peer.network(), [3, 5]);
        assert_eq!(bytes(&peer.reached()), [1, 2, 4]);
    });
}

/// What the player does after a message to a busy network handler keeps its place behind it.
#[test]
fn a_packet_waits_behind_a_busy_network_handler() {
    with_peer(|peer| {
        let connection = peer.transport.connection.as_ref().unwrap();
        let punch = || {
            let packet = horizon_protocol::packets::play::Serverbound::Punch(
                horizon_protocol::packets::Empty,
            );
            let event = NetEvent::Packet(1, Box::new(packet), 0);
            peer.events.prepare(event).ok().unwrap()
        };
        assert!(connection.queue_packet(punch()).is_some(), "nothing waits");
        peer.network.busy.store(true, Ordering::Relaxed);
        peer.receive(NETWORK, 1);
        peer.receive(MAIN, 2);
        assert!(connection.queue_packet(punch()).is_none());
        peer.sweep();
        assert!(peer.main.try_recv_owned().is_err(), "all wait behind 1");
        peer.network.busy.store(false, Ordering::Relaxed);
        peer.sweep();
        assert_eq!(peer.network(), [1]);
        let next = || peer.main.try_recv_owned().unwrap().into_parts().0;
        assert!(matches!(next(), NetEvent::RawPayload(_)));
        assert!(matches!(next(), NetEvent::Packet(1, ..)));
        assert!(!connection.payloads_pending());
    });
}

#[test]
fn one_peer_hands_over_only_so_many_at_once_and_the_rest_in_order() {
    with_peer(|peer| {
        let most = ROOTS;
        (0..most + 10).for_each(|n| peer.receive(MAIN, n as u8));
        let mut first = peer.reached();
        assert_eq!(first.len(), most);
        peer.sweep();
        assert_eq!(peer.reached().len(), 0);
        first.drain(..3);
        peer.sweep();
        assert_eq!(
            bytes(&peer.reached()),
            [most as u8, most as u8 + 1, most as u8 + 2]
        );
        drop(first);
        peer.sweep();
        assert_eq!(
            bytes(&peer.reached()),
            Vec::from_iter(most as u8 + 3..most as u8 + 10)
        );
    });
}

#[test]
fn large_messages_do_not_fill_the_queue_all_players_share() {
    with_peer(|peer| {
        for n in 0..4 {
            let mut data = vec![0; BYTES * 2 / 5];
            data[0] = n;
            let incoming = peer.sized(MAIN, data).unwrap();
            dispatch(incoming, peer.endpoint.clone(), peer.queue());
        }
        let first = peer.reached();
        assert_eq!(bytes(&first), [0, 1]);
        drop(first);
        peer.sweep();
        assert_eq!(bytes(&peer.reached()), [2, 3]);
        // One larger than the limit still goes, alone.
        for n in [4, 5] {
            let mut data = vec![0; BYTES * 2];
            data[0] = n;
            let incoming = peer.sized(MAIN, data).unwrap();
            dispatch(incoming, peer.endpoint.clone(), peer.queue());
        }
        let alone = peer.reached();
        assert_eq!(bytes(&alone), [4]);
        drop(alone);
        peer.sweep();
        assert_eq!(bytes(&peer.reached()), [5]);
    });
}

#[test]
fn messages_behind_one_that_closes_the_connection_do_not_run() {
    with_peer(|peer| {
        (0..most_and_more()).for_each(|n| peer.receive(MAIN, n as u8));
        let mut reached = peer.reached();
        // The connection closes while the first one runs.
        peer.transport.close();
        drop(reached.remove(0));
        peer.sweep();
        assert_eq!(peer.reached().len(), 0, "the waiting ones are gone");
        for (_, event) in &reached {
            let NetEvent::RawPayload(delivery) = event else {
                unreachable!()
            };
            assert!(
                !delivery.incoming.epoch.active(),
                "the main thread skips it"
            );
        }
    });
}
fn most_and_more() -> usize {
    ROOTS + 10
}
