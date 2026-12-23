//! A player's packets and their mods' payloads reach the game in the order received.
use super::{io_pool::Session, *};
use crate::raw_payloads::test_support;

fn with_id(encoded: Vec<u8>) -> (i32, Vec<u8>) {
    let mut reader = horizon_protocol::buf::Reader::new(&encoded);
    let id = reader.varint().unwrap();
    (
        id,
        encoded[horizon_protocol::buf::varint_size(id)..].to_vec(),
    )
}

/// The owner's connection, having sent one payload more than may be handed over at once.
fn with_a_waiting_payload(
    run: impl FnOnce(&mut crate::lan::Lan, &mut PlayConn, &dyn Fn() -> Vec<Vec<u8>>),
) {
    test_support::with_peer(|transport| {
        let config = crate::lan::NetConfig {
            announce: false,
            listen: false,
            singleplayer_profile: Some(("Owner".to_owned(), 1)),
            ..crate::lan::NetConfig::loopback(0, "Order".into(), 8)
        };
        let mut lan = crate::lan::Lan::start_with(Arc::new(SyncData::empty()), config).unwrap();
        let mut c = test_play_conn(&lan, 1, 1, None);
        let (sender, sent) = PlayerSender::payload_executor_test_sender(transport.clone());
        c.payload_transport = transport;
        c.payload_sender = sender;
        (0..65).for_each(|n| receive(&mut c, payload(n)));
        run(&mut lan, &mut c, &sent);
    });
}
fn payload(byte: u8) -> play::Serverbound {
    play::Serverbound::CustomPayload(cfg::CustomPayload {
        channel: test_support::CHANNEL.into(),
        data: vec![byte],
    })
}
fn receive(c: &mut PlayConn, packet: play::Serverbound) {
    let (id, body) = with_id(packet.encode());
    assert!(matches!(c.packet(id, body), io_pool::Verdict::Go));
}
fn polled(lan: &mut crate::lan::Lan) -> Vec<NetEvent> {
    lan.poll().into_iter().map(|r| r.into_parts().0).collect()
}
fn swing(event: &NetEvent) -> bool {
    matches!(event, NetEvent::Packet(1, packet, _) if matches!(**packet, play::Serverbound::Punch(_)))
}

#[test]
fn a_packet_never_overtakes_a_payload_that_waits() {
    with_a_waiting_payload(|lan, c, _| {
        let reserved = lan.shared.events.stats().reserved_bytes;
        receive(c, play::Serverbound::Punch(Empty));
        assert!(
            lan.shared.events.stats().reserved_bytes > reserved,
            "a waiting packet is charged like one in the queue"
        );
        let first = polled(lan);
        assert_eq!(first.len(), 64);
        assert!(first.iter().all(|e| matches!(e, NetEvent::RawPayload(_))));
        // The tick ran them.
        drop(first);
        c.tick(Instant::now());
        let rest = polled(lan);
        assert!(matches!(rest[0], NetEvent::RawPayload(_)));
        assert!(rest.len() == 2 && swing(&rest[1]));
    });
}

/// A live export grants no tick before its fence is echoed: what was sent before the fence is
/// handed over without one, and the limit holds again after it.
#[test]
fn an_export_fence_needs_no_tick() {
    with_a_waiting_payload(|lan, c, sent| {
        receive(c, play::Serverbound::Punch(Empty));
        let fence = 7_u64.to_be_bytes().to_vec();
        let verdict = c.packet(crate::net::EXPORT_FENCE, fence);
        assert!(matches!(verdict, io_pool::Verdict::Go));
        assert_eq!(sent().len(), 1, "echoed at once");
        let events = polled(lan);
        assert_eq!(events.len(), 66);
        assert!(swing(&events[65]));
        receive(c, payload(66));
        assert!(polled(lan).is_empty(), "the next one waits for the tick");
    });
}
