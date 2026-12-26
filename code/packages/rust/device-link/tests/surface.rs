//! The smaller doors of the fakes and wrappers: each fault is injected, seen
//! as its typed result, and followed by a working link.

use std::time::Duration;

use device_link::fake::{
    LinkEffect, LinkOp, MemoryConnector, MemoryLink, MemoryPacketLink, CAPACITY, MAX_PACKETS,
};
use device_link::*;
use fault_plan::FaultPlan;
use mono_clock::{MonoClock, SimClock, Ticks, Wait};

type Plan = FaultPlan<LinkOp, LinkEffect>;

fn props(direction: Direction) -> LinkProperties {
    LinkProperties {
        direction,
        duplex: Duplex::Full,
        delivery: Delivery::Buffered,
        epoch: 7,
    }
}

fn link() -> MemoryLink {
    MemoryLink::new(
        SimClock::new(),
        props(Direction::Bidirectional),
        Plan::new(),
    )
}

#[test]
fn a_fault_added_later_and_a_pulled_cable() {
    let mut l = link();
    l.faults_mut().queue(LinkOp::Write, LinkEffect::Busy);
    assert_eq!(
        l.write(b"a", Wait::NoWait),
        Err(WriteError::nothing_sent(LinkError::Busy))
    );
    l.write(b"a", Wait::NoWait).unwrap();
    l.disconnect();
    assert!(!l.is_open());
    assert_eq!(
        l.write(b"b", Wait::NoWait),
        Err(WriteError::nothing_sent(LinkError::Disconnected))
    );
    assert_eq!(l.written(), b"a");
    // Closing wins over the pulled cable, and pulling a closed one is nothing.
    l.close().unwrap();
    l.disconnect();
    assert_eq!(l.read(&mut [0; 1], Wait::NoWait), Err(LinkError::Closed));
    // Recovery is a new link.
    link().write(b"b", Wait::NoWait).unwrap();
}

#[test]
fn wrappers_report_the_properties_underneath() {
    let boxed: Box<dyn ByteLink> = Box::new(link());
    assert_eq!(boxed.properties(), props(Direction::Bidirectional));
    let stream = PacketStream::new(MemoryPacketLink::new(
        SimClock::new(),
        props(Direction::Bidirectional),
        4,
        Plan::new(),
    ))
    .unwrap();
    assert_eq!(stream.properties(), props(Direction::Bidirectional));
}

/// Every later call on a dead stream gives the answer that killed it, without
/// touching the link underneath.
#[test]
fn a_dead_stream_does_not_call_the_link_again() {
    let mut plan = Plan::new();
    plan.queue(LinkOp::Send, LinkEffect::Disconnect { after: 0 });
    let inner = MemoryPacketLink::new(SimClock::new(), props(Direction::Bidirectional), 4, plan);
    let mut s = PacketStream::new(inner).unwrap();
    assert!(s.write(b"abc", Wait::NoWait).is_err());
    let calls = s.inner().faults().calls();
    assert_eq!(
        s.write(b"abc", Wait::NoWait),
        Err(WriteError::nothing_sent(LinkError::Disconnected))
    );
    assert_eq!(
        s.read(&mut [0; 4], Wait::NoWait),
        Err(LinkError::Disconnected)
    );
    assert_eq!(s.inner().faults().calls(), calls);
}

#[test]
fn a_write_only_packet_link_cannot_be_read_but_can_be_sent_on() {
    let mut l = MemoryPacketLink::new(SimClock::new(), props(Direction::WriteOnly), 4, Plan::new());
    assert_eq!(
        l.recv(&mut [0; 4], Wait::NoWait),
        Err(LinkError::Unsupported)
    );
    l.send(b"ok", Wait::NoWait).unwrap();
}

#[test]
fn the_packet_count_is_capped() {
    let mut l = MemoryPacketLink::new(
        SimClock::new(),
        props(Direction::Bidirectional),
        1,
        Plan::new(),
    );
    for _ in 0..MAX_PACKETS {
        l.send(b"x", Wait::NoWait).unwrap();
        assert!(l.push_incoming_packet(b"y"));
    }
    assert_eq!(l.send(b"x", Wait::NoWait), Err(LinkError::TooLarge));
    assert!(!l.push_incoming_packet(b"y"));
    // Reading one frees one place.
    assert_eq!(l.recv(&mut [0; 1], Wait::NoWait), Ok(1));
    assert!(l.push_incoming_packet(b"y"));
}

#[test]
fn the_packet_bytes_are_capped() {
    let big = vec![0u8; CAPACITY / 2 + 1];
    let mut l = MemoryPacketLink::new(
        SimClock::new(),
        props(Direction::Bidirectional),
        big.len(),
        Plan::new(),
    );
    l.send(&big, Wait::NoWait).unwrap();
    assert_eq!(l.send(&big, Wait::NoWait), Err(LinkError::TooLarge));
    assert!(l.push_incoming_packet(&big));
    assert!(!l.push_incoming_packet(&big));
    // The link is alive and a small packet still fits.
    l.send(b"ok", Wait::NoWait).unwrap();
}

#[test]
fn connect_waits_are_honoured() {
    let clock = SimClock::new();
    let second = Duration::from_secs(1);
    let mut faults = Plan::new();
    for effect in [
        LinkEffect::Slow(second),
        LinkEffect::Slow(second),
        LinkEffect::Slow(second),
        LinkEffect::Timeout,
    ] {
        faults.queue(LinkOp::Connect, effect);
    }
    let c = clock.clone();
    let mut connector = MemoryConnector::new(clock.clone(), faults, move |_| {
        MemoryLink::new(c.clone(), props(Direction::Bidirectional), Plan::new())
    });
    let mut connect = |wait| connector.connect(wait).map(|l| l.properties().epoch);

    // Past its deadline: nothing is tried.
    assert_eq!(connect(Wait::Until(Ticks(0))), Err(ConnectError::Timeout));
    // Slow cannot happen without waiting.
    assert_eq!(connect(Wait::NoWait), Err(ConnectError::Timeout));
    // Slower than the deadline.
    let short = Wait::after(&clock, second / 2);
    assert_eq!(connect(short), Err(ConnectError::Timeout));
    // Slow but in time: it works, and no failure used an epoch.
    let before = clock.now();
    assert_eq!(connect(Wait::after(&clock, second * 2)), Ok(1));
    assert!(clock.now() > before);
    // A timeout without a deadline does not move time.
    let before = clock.now();
    assert_eq!(connect(Wait::NoWait), Err(ConnectError::Timeout));
    assert_eq!(clock.now(), before);
    assert_eq!(connect(Wait::NoWait), Ok(2));
}
