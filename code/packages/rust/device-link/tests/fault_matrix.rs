//! Every injectable effect on every operation: injected, reported as its typed
//! error, and recovered from. "Recovered" means: on the same link if it is
//! still alive, else on a new epoch from the connector, the whole message
//! arrives.

use std::time::Duration;

use device_link::fake::{LinkEffect, LinkOp, MemoryConnector, MemoryLink, MemoryPacketLink};
use device_link::*;
use fault_plan::FaultPlan;
use mono_clock::{SimClock, Wait};

type Plan = FaultPlan<LinkOp, LinkEffect>;

fn props() -> LinkProperties {
    LinkProperties {
        direction: Direction::Bidirectional,
        duplex: Duplex::Half,
        delivery: Delivery::Acked,
        epoch: 0,
    }
}

const SLOW: LinkEffect = LinkEffect::Slow(Duration::from_secs(9));

/// A connector whose first link carries `first`; later links are healthy.
fn connector(clock: SimClock, first: Plan) -> MemoryConnector<impl FnMut(u32) -> MemoryLink> {
    let c = clock.clone();
    let mut first = Some(first);
    MemoryConnector::new(clock, Plan::new(), move |_| {
        let mut l = MemoryLink::new(c.clone(), props(), first.take().unwrap_or_default());
        l.push_incoming(b"reply");
        l
    })
}

fn after(clock: &SimClock) -> Wait {
    Wait::after(clock, Duration::from_secs(1))
}

fn one(op: LinkOp, effect: LinkEffect) -> Plan {
    let mut plan = Plan::new();
    plan.queue(op, effect);
    plan
}

/// Recovery for a failed operation: keep a live link, else reconnect.
fn recovered(mut link: MemoryLink, c: &mut impl Connector<Link = MemoryLink>, clock: &SimClock) {
    if !link.is_open() {
        let old = link.properties().epoch;
        link = c.connect(after(clock)).unwrap();
        assert!(link.properties().epoch > old);
    }
    let before = link.written().len();
    link.write(b"message", after(clock)).unwrap();
    assert_eq!(&link.written()[before..], b"message");
    let mut buf = [0; 16];
    assert!(link.read(&mut buf, after(clock)).unwrap() > 0);
}

#[test]
fn write_faults() {
    let cases = [
        (LinkEffect::Timeout, LinkError::Timeout, 0),
        (LinkEffect::Partial { accept: 3 }, LinkError::Timeout, 3),
        (
            LinkEffect::Disconnect { after: 2 },
            LinkError::Disconnected,
            2,
        ),
        (LinkEffect::Busy, LinkError::Busy, 0),
        (LinkEffect::Os(32), LinkError::Os(32), 0),
        (LinkEffect::AccessDenied, LinkError::AccessDenied, 0),
        (LinkEffect::Protocol, LinkError::Protocol, 0),
        (SLOW, LinkError::Timeout, 0),
    ];
    for (effect, error, arrived) in cases {
        let clock = SimClock::new();
        let mut c = connector(clock.clone(), one(LinkOp::Write, effect));
        let mut link = c.connect(after(&clock)).unwrap();
        let got = link.write(b"message", after(&clock)).unwrap_err();
        assert_eq!(got.error, error, "{effect:?}");
        assert_eq!(got.progress.at_least(), arrived, "{effect:?}");
        assert_eq!(link.written(), &b"message"[..arrived], "{effect:?}");
        recovered(link, &mut c, &clock);
    }
}

#[test]
fn read_faults() {
    let cases = [
        (LinkEffect::Timeout, Err(LinkError::Timeout)),
        (
            LinkEffect::Disconnect { after: 0 },
            Err(LinkError::Disconnected),
        ),
        (LinkEffect::Disconnect { after: 2 }, Ok(2)),
        (LinkEffect::Busy, Err(LinkError::Busy)),
        (LinkEffect::Os(5), Err(LinkError::Os(5))),
        (LinkEffect::AccessDenied, Err(LinkError::AccessDenied)),
        (LinkEffect::Protocol, Err(LinkError::Protocol)),
        (SLOW, Err(LinkError::Timeout)),
        (LinkEffect::ZeroLength, Ok(0)),
        (LinkEffect::Short { max: 1 }, Ok(1)),
    ];
    for (effect, want) in cases {
        let clock = SimClock::new();
        let mut c = connector(clock.clone(), one(LinkOp::Read, effect));
        let mut link = c.connect(after(&clock)).unwrap();
        assert_eq!(link.read(&mut [0; 16], after(&clock)), want, "{effect:?}");
        recovered(link, &mut c, &clock);
    }
}

#[test]
fn close_faults_still_close() {
    for (effect, error) in [
        (LinkEffect::Timeout, LinkError::Timeout),
        (LinkEffect::Os(9), LinkError::Os(9)),
        (LinkEffect::AccessDenied, LinkError::AccessDenied),
        (LinkEffect::Protocol, LinkError::Protocol),
    ] {
        let clock = SimClock::new();
        let mut c = connector(clock.clone(), one(LinkOp::Close, effect));
        let mut link = c.connect(after(&clock)).unwrap();
        assert_eq!(link.close(), Err(error));
        assert_eq!(link.close(), Ok(()), "idempotent");
        assert!(!link.is_open());
        recovered(link, &mut c, &clock);
    }
}

#[test]
fn connect_faults() {
    let cases = [
        (LinkEffect::Timeout, ConnectError::Timeout),
        (LinkEffect::Busy, ConnectError::Busy),
        (LinkEffect::Os(1), ConnectError::Os(1)),
        (LinkEffect::AccessDenied, ConnectError::AccessDenied),
        (LinkEffect::IdentityChanged, ConnectError::IdentityChanged),
        (LinkEffect::Disconnect { after: 0 }, ConnectError::NotFound),
        (SLOW, ConnectError::Timeout),
    ];
    for (effect, want) in cases {
        let clock = SimClock::new();
        let c2 = clock.clone();
        let mut c = MemoryConnector::new(clock.clone(), one(LinkOp::Connect, effect), move |_| {
            MemoryLink::new(c2.clone(), props(), Plan::new())
        });
        assert_eq!(
            c.connect(after(&clock)).map(|_| ()),
            Err(want),
            "{effect:?}"
        );
        let link = c.connect(after(&clock)).unwrap();
        assert_eq!(link.properties().epoch, 1, "a failure uses no epoch");
    }
}

fn packets(plan: Plan, clock: &SimClock) -> MemoryPacketLink {
    let mut l = MemoryPacketLink::new(clock.clone(), props(), 4, plan);
    assert!(l.push_incoming_packet(b"one"));
    assert!(l.push_incoming_packet(b"two"));
    assert!(l.push_incoming_packet(b"six"));
    l
}

#[test]
fn send_faults_through_the_stream_adapter() {
    // (effect on the second packet, error, packets the peer got)
    let cases: [(LinkEffect, Option<LinkError>, &[&str]); 11] = [
        (LinkEffect::Timeout, Some(LinkError::Timeout), &["abcd"]),
        (
            LinkEffect::Partial { accept: 1 },
            Some(LinkError::Timeout),
            &["abcd"],
        ),
        (
            LinkEffect::Disconnect { after: 0 },
            Some(LinkError::Disconnected),
            &["abcd"],
        ),
        (
            LinkEffect::Disconnect { after: 9 },
            Some(LinkError::Disconnected),
            &["abcd", "ef"],
        ),
        (LinkEffect::Busy, Some(LinkError::Busy), &["abcd"]),
        (LinkEffect::Os(2), Some(LinkError::Os(2)), &["abcd"]),
        (
            LinkEffect::AccessDenied,
            Some(LinkError::AccessDenied),
            &["abcd"],
        ),
        (LinkEffect::Protocol, Some(LinkError::Protocol), &["abcd"]),
        (SLOW, Some(LinkError::Timeout), &["abcd"]),
        (LinkEffect::DropPacket, None, &["abcd"]),
        (LinkEffect::DuplicatePacket, None, &["abcd", "ef", "ef"]),
    ];
    for (effect, error, got) in cases {
        let clock = SimClock::new();
        let mut plan = Plan::new();
        plan.queue_after(LinkOp::Send, 1, effect);
        let mut s = PacketStream::new(packets(plan, &clock)).unwrap();
        let result = s.write(b"abcdef", after(&clock));
        assert_eq!(result.err().map(|e| e.error), error, "{effect:?}");
        if let Err(e) = result {
            assert_eq!(e.progress, Progress::AtLeast(4), "{effect:?}");
        }
        let sent: Vec<&[u8]> = s.inner().sent().iter().map(Vec::as_slice).collect();
        let want: Vec<&[u8]> = got.iter().map(|s| s.as_bytes()).collect();
        assert_eq!(sent, want, "{effect:?}");
        // Recovery: the same link if alive, else a new one.
        if let Some(fatal @ (LinkError::Disconnected | LinkError::Protocol)) = error {
            assert_eq!(s.write(b"x", after(&clock)).unwrap_err().error, fatal);
            assert_eq!(s.read(&mut [0; 16], after(&clock)), Err(fatal));
            s = PacketStream::new(packets(Plan::new(), &clock)).unwrap();
        }
        let start = s.inner().sent().len();
        s.write(b"again!", after(&clock)).unwrap();
        assert_eq!(s.inner().sent()[start..].concat(), b"again!");
    }
}

#[test]
fn recv_faults_through_the_stream_adapter() {
    let cases: [(LinkEffect, Result<&str, LinkError>); 11] = [
        (LinkEffect::Timeout, Err(LinkError::Timeout)),
        (
            LinkEffect::Disconnect { after: 0 },
            Err(LinkError::Disconnected),
        ),
        (LinkEffect::Busy, Err(LinkError::Busy)),
        (LinkEffect::Os(3), Err(LinkError::Os(3))),
        (LinkEffect::AccessDenied, Err(LinkError::AccessDenied)),
        (LinkEffect::Protocol, Err(LinkError::Protocol)),
        (SLOW, Err(LinkError::Timeout)),
        (LinkEffect::Overclaim, Err(LinkError::Protocol)),
        (LinkEffect::ZeroLength, Ok("")),
        (LinkEffect::DropPacket, Ok("two")),
        (LinkEffect::DuplicatePacket, Ok("one")),
    ];
    for (effect, want) in cases {
        let clock = SimClock::new();
        let mut s = PacketStream::new(packets(one(LinkOp::Recv, effect), &clock)).unwrap();
        let mut buf = [0; 16];
        let got = s.read(&mut buf, after(&clock));
        assert_eq!(
            got.map(|n| &buf[..n]),
            want.map(str::as_bytes),
            "{effect:?}"
        );
        if let Err(fatal @ (LinkError::Disconnected | LinkError::Protocol)) = want {
            assert_eq!(s.read(&mut buf, after(&clock)), Err(fatal));
            assert_eq!(s.write(b"x", after(&clock)).unwrap_err().error, fatal);
            s = PacketStream::new(packets(Plan::new(), &clock)).unwrap();
        }
        assert!(s.read(&mut buf, after(&clock)).unwrap() > 0);
    }
}
