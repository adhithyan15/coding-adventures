//! Huge counts, zero sizes, past deadlines and links that lie.

use std::time::Duration;

use device_link::fake::{
    LinkEffect, LinkOp, MemoryConnector, MemoryLink, MemoryPacketLink, CAPACITY,
};
use device_link::*;
use fault_plan::FaultPlan;
use mono_clock::{SimClock, Ticks, Wait};

type Plan = FaultPlan<LinkOp, LinkEffect>;

fn props(direction: Direction) -> LinkProperties {
    LinkProperties {
        direction,
        duplex: Duplex::Full,
        delivery: Delivery::Unacked,
        epoch: 0,
    }
}

fn link(plan: Plan) -> MemoryLink {
    MemoryLink::new(SimClock::new(), props(Direction::Bidirectional), plan)
}

#[test]
fn huge_accept_and_after_are_clamped() {
    for effect in [
        LinkEffect::Partial { accept: usize::MAX },
        LinkEffect::Disconnect { after: usize::MAX },
    ] {
        let mut plan = Plan::new();
        plan.queue(LinkOp::Write, effect);
        let mut l = link(plan);
        let e = l.write(b"abc", Wait::NoWait).unwrap_err();
        assert_eq!(e.progress.at_least(), 3);
        assert_eq!(l.written(), b"abc");
    }
}

#[test]
fn a_huge_slow_saturates() {
    let mut plan = Plan::new();
    plan.queue(LinkOp::Write, LinkEffect::Slow(Duration::MAX));
    let mut l = link(plan);
    let e = l.write(b"a", Wait::Until(Ticks(u64::MAX))).unwrap_err();
    assert_eq!(e.error, LinkError::Timeout);
}

#[test]
fn zero_buffers_and_past_deadlines_touch_nothing() {
    let mut l = link(Plan::new());
    l.push_incoming(b"x");
    assert_eq!(l.read(&mut [], Wait::NoWait), Ok(0));
    assert_eq!(
        l.read(&mut [0; 4], Wait::Until(Ticks(0))),
        Err(LinkError::Timeout)
    );
    assert_eq!(
        l.write(b"y", Wait::Until(Ticks(0))).unwrap_err().error,
        LinkError::Timeout
    );
    assert_eq!(l.faults().calls(), 0);
    assert_eq!(l.unread(), 1);
    assert!(l.written().is_empty());
}

#[test]
fn write_only_links_cannot_be_read() {
    let mut l = MemoryLink::new(SimClock::new(), props(Direction::WriteOnly), Plan::new());
    assert_eq!(
        l.read(&mut [0; 1], Wait::NoWait),
        Err(LinkError::Unsupported)
    );
}

#[test]
fn capacity_is_enforced() {
    let mut l = link(Plan::new());
    let block = vec![0u8; CAPACITY / 2 + 1];
    l.write(&block, Wait::NoWait).unwrap();
    assert_eq!(
        l.write(&block, Wait::NoWait),
        Err(WriteError::nothing_sent(LinkError::TooLarge))
    );
}

#[test]
fn packet_sizes_of_one_and_the_largest_number() {
    let mut one = PacketStream::new_lossy(MemoryPacketLink::new(
        SimClock::new(),
        props(Direction::Bidirectional),
        0, // counts as 1
        Plan::new(),
    ));
    one.write(b"abc", Wait::NoWait).unwrap();
    assert_eq!(one.inner().sent().len(), 3);

    let mut huge = PacketStream::new_lossy(MemoryPacketLink::new(
        SimClock::new(),
        props(Direction::Bidirectional),
        usize::MAX,
        Plan::new(),
    ));
    huge.write(b"abc", Wait::NoWait).unwrap();
    assert_eq!(huge.inner().sent().len(), 1);
    // No buffer of that size is ever made.
    assert_eq!(
        huge.read(&mut [0; 8], Wait::NoWait),
        Err(LinkError::TooLarge)
    );
}

#[test]
fn oversized_packets_and_short_buffers_are_refused_before_io() {
    let mut l = MemoryPacketLink::new(
        SimClock::new(),
        props(Direction::Bidirectional),
        4,
        Plan::new(),
    );
    assert_eq!(l.send(b"12345", Wait::NoWait), Err(LinkError::TooLarge));
    assert_eq!(l.recv(&mut [0; 3], Wait::NoWait), Err(LinkError::TooLarge));
    assert!(!l.push_incoming_packet(b"12345"));
    assert_eq!(l.faults().calls(), 0);
}

/// A broken adapter underneath: claims to have received more than the buffer.
struct Liar;
impl PacketLink for Liar {
    fn max_payload(&self) -> usize {
        0
    }
    fn send(&mut self, _: &[u8], _: Wait) -> Result<(), LinkError> {
        Ok(())
    }
    fn recv(&mut self, _: &mut [u8], _: Wait) -> Result<usize, LinkError> {
        Ok(usize::MAX)
    }
    fn properties(&self) -> LinkProperties {
        props(Direction::Bidirectional)
    }
    fn close(&mut self) -> Result<(), LinkError> {
        Ok(())
    }
}

#[test]
fn a_lying_packet_link_is_a_protocol_error() {
    let mut s = PacketStream::new_lossy(Liar);
    assert_eq!(s.read(&mut [0; 8], Wait::NoWait), Err(LinkError::Protocol));
    // Nothing it says or takes can be trusted any more.
    assert_eq!(s.read(&mut [0; 8], Wait::NoWait), Err(LinkError::Protocol));
    assert_eq!(
        s.write(b"abc", Wait::NoWait),
        Err(WriteError::nothing_sent(LinkError::Protocol))
    );
}

#[test]
fn closing_the_adapter_drops_buffered_bytes() {
    let mut inner = MemoryPacketLink::new(
        SimClock::new(),
        props(Direction::Bidirectional),
        8,
        Plan::new(),
    );
    inner.push_incoming_packet(b"secret");
    let mut s = PacketStream::new_lossy(inner);
    assert_eq!(s.read(&mut [0; 2], Wait::NoWait), Ok(2));
    s.close().unwrap();
    assert_eq!(s.read(&mut [0; 2], Wait::NoWait), Err(LinkError::Closed));
}

#[test]
fn epochs_never_wrap() {
    let clock = SimClock::new();
    let c = clock.clone();
    let mut connector = MemoryConnector::new(clock, Plan::new(), move |_| {
        MemoryLink::new(c.clone(), props(Direction::Bidirectional), Plan::new())
    })
    .starting_after(u32::MAX - 1);
    assert_eq!(
        connector.connect(Wait::NoWait).unwrap().properties().epoch,
        u32::MAX
    );
    assert_eq!(
        connector.connect(Wait::NoWait).map(|_| ()),
        Err(ConnectError::Unsupported)
    );
}

#[test]
fn errors_display_without_data() {
    for e in [
        LinkError::Timeout,
        LinkError::Disconnected,
        LinkError::Busy,
        LinkError::Closed,
        LinkError::AccessDenied,
        LinkError::Protocol,
        LinkError::TooLarge,
        LinkError::Unsupported,
        LinkError::Os(-1),
    ] {
        assert!(!e.to_string().is_empty());
    }
}

/// DIO02 rule 3: nobody gets a stream with holes by accident.
#[test]
fn an_unacked_transport_needs_the_lossy_constructor() {
    for (delivery, accepted) in [
        (Delivery::Acked, true),
        (Delivery::Buffered, true),
        (Delivery::Unacked, false),
    ] {
        let properties = LinkProperties {
            delivery,
            ..props(Direction::Bidirectional)
        };
        let mut plan = Plan::new();
        plan.queue(LinkOp::Send, LinkEffect::DropPacket);
        let inner = MemoryPacketLink::new(SimClock::new(), properties, 2, plan);
        match PacketStream::new(inner) {
            Ok(_) => assert!(accepted, "{delivery:?}"),
            Err(refused) => {
                assert!(!accepted, "{delivery:?}");
                assert_eq!(format!("{refused:?}"), "LossyTransport");
                // The link comes back untouched, and the explicit choice
                // gets the stream it asked for, hole included.
                assert_eq!(refused.0.faults().calls(), 0);
                let mut stream = PacketStream::new_lossy(refused.0);
                stream.write(b"abcd", Wait::NoWait).unwrap();
                assert_eq!(stream.inner().sent(), [b"cd".to_vec()]);
            }
        }
    }
}
