//! A bound connector takes its own device and no other.

use std::cell::RefCell;
use std::rc::Rc;

use device_link::fake::{LinkEffect, LinkOp, MemoryConnector, MemoryLink, MemoryPacketLink};
use device_link::*;
use fault_plan::FaultPlan;
use mono_clock::{SimClock, Wait};

struct Named(MemoryLink, Option<Fingerprint>);
impl Identified for Named {
    fn fingerprint(&self) -> Option<Fingerprint> {
        self.1
    }
}
impl ByteLink for Named {
    fn write(&mut self, data: &[u8], wait: Wait) -> Result<(), WriteError> {
        self.0.write(data, wait)
    }
    fn read(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError> {
        self.0.read(buf, wait)
    }
    fn properties(&self) -> LinkProperties {
        self.0.properties()
    }
    fn close(&mut self) -> Result<(), LinkError> {
        self.0.close()
    }
}

/// Hands out links whose fingerprints are the listed ones, in order.
struct Devices<C> {
    inner: C,
    next: std::vec::IntoIter<Option<Fingerprint>>,
}
impl<C: Connector<Link = MemoryLink>> Connector for Devices<C> {
    type Link = Named;
    fn connect(&mut self, wait: Wait) -> Result<Named, ConnectError> {
        let link = self.inner.connect(wait)?;
        Ok(Named(link, self.next.next().flatten()))
    }
}

#[test]
fn a_swapped_or_nameless_device_is_refused_then_the_original_is_taken() {
    let clock = SimClock::new();
    let properties = LinkProperties {
        direction: Direction::Bidirectional,
        duplex: Duplex::Half,
        delivery: Delivery::Acked,
        epoch: 1,
    };
    let c = clock.clone();
    let inner = MemoryConnector::new(clock, FaultPlan::new(), move |_| {
        MemoryLink::new(c.clone(), properties, FaultPlan::new())
    });
    let (one, two) = (Some(Fingerprint([1; 32])), Some(Fingerprint([2; 32])));
    let devices = Devices {
        inner,
        next: vec![one, two, None, one, two].into_iter(),
    };
    let mut bound = BoundConnector::new(devices, None);
    assert!(bound.connect(Wait::NoWait).is_ok());
    assert_eq!(bound.seen(), one);
    bound.bind(bound.seen());
    for _ in 0..2 {
        assert_eq!(
            bound.connect(Wait::NoWait).err(),
            Some(ConnectError::IdentityChanged)
        );
    }
    assert!(bound.connect(Wait::NoWait).is_ok());
    // A person said to forget the old printer.
    bound.bind(None);
    assert!(bound.connect(Wait::NoWait).is_ok());
    assert_eq!(bound.seen(), two);
    assert_eq!(format!("{:?}", one.unwrap()), "Fingerprint(***)");
}

/// A link that notes, outside itself, what was done to it: a refused link is
/// dropped by the connector, so this is the only way to see what happened.
struct Watched {
    link: MemoryLink,
    fingerprint: Option<Fingerprint>,
    log: Rc<RefCell<Vec<&'static str>>>,
}
impl Identified for Watched {
    fn fingerprint(&self) -> Option<Fingerprint> {
        self.fingerprint
    }
}
impl ByteLink for Watched {
    fn write(&mut self, data: &[u8], wait: Wait) -> Result<(), WriteError> {
        self.log.borrow_mut().push("write");
        self.link.write(data, wait)
    }
    fn read(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError> {
        self.log.borrow_mut().push("read");
        self.link.read(buf, wait)
    }
    fn properties(&self) -> LinkProperties {
        self.link.properties()
    }
    fn close(&mut self) -> Result<(), LinkError> {
        let result = self.link.close();
        self.log.borrow_mut().push(match result {
            Ok(()) => "closed",
            Err(_) => "close failed",
        });
        result
    }
}

/// Devices `ids[0]`, `ids[1]`, ... one per successful inner connection; the
/// first link's close fails.
struct WatchedDevices<C> {
    inner: C,
    ids: std::vec::IntoIter<Option<Fingerprint>>,
    log: Rc<RefCell<Vec<&'static str>>>,
}
impl<C: Connector<Link = MemoryLink>> Connector for WatchedDevices<C> {
    type Link = Watched;
    fn connect(&mut self, wait: Wait) -> Result<Watched, ConnectError> {
        let link = self.inner.connect(wait)?;
        Ok(Watched {
            link,
            fingerprint: self.ids.next().flatten(),
            log: self.log.clone(),
        })
    }
}

#[test]
fn faults_around_a_binding_are_reported_and_recovered_from() {
    let clock = SimClock::new();
    let properties = LinkProperties {
        direction: Direction::Bidirectional,
        duplex: Duplex::Half,
        delivery: Delivery::Acked,
        epoch: 0,
    };
    let mut connect_faults = FaultPlan::new();
    connect_faults.queue(LinkOp::Connect, LinkEffect::Busy);
    let c = clock.clone();
    let mut first = true;
    let inner = MemoryConnector::new(clock, connect_faults, move |_| {
        let mut faults = FaultPlan::new();
        if std::mem::take(&mut first) {
            faults.queue(LinkOp::Close, LinkEffect::Os(5));
        }
        MemoryLink::new(c.clone(), properties, faults)
    });
    let (mine, other) = (Fingerprint([1; 32]), Fingerprint([2; 32]));
    let log = Rc::new(RefCell::new(Vec::new()));
    let devices = WatchedDevices {
        inner,
        ids: vec![Some(other), Some(mine)].into_iter(),
        log: log.clone(),
    };
    let mut bound = BoundConnector::new(devices, Some(mine));

    // The transport fails: its own error, not an identity verdict.
    assert_eq!(bound.connect(Wait::NoWait).err(), Some(ConnectError::Busy));
    assert!(log.borrow().is_empty());

    // Another device answers and closing it fails too: still refused, and
    // nothing was said to it or heard from it.
    assert_eq!(
        bound.connect(Wait::NoWait).err(),
        Some(ConnectError::IdentityChanged)
    );
    assert_eq!(*log.borrow(), ["close failed"]);
    assert!(bound.seen().is_none());

    // The right one comes back, on a later epoch.
    let mut link = bound.connect(Wait::NoWait).unwrap();
    assert!(link.properties().epoch > 1);
    assert!(bound.seen() == Some(mine));
    link.write(b"ok", Wait::NoWait).unwrap();
    assert_eq!(link.link.written(), b"ok");
}

/// An unannounced swap, injected through the plan: the bound connector refuses
/// it every time it happens, and only the original device or a person's
/// decision gets a link again.
#[test]
fn an_injected_swap_never_yields_a_link_to_another_device() {
    let clock = SimClock::new();
    let properties = LinkProperties {
        direction: Direction::Bidirectional,
        duplex: Duplex::Half,
        delivery: Delivery::Acked,
        epoch: 0,
    };
    let mine = Some(Fingerprint([1; 32]));
    for device in [mine, None] {
        let mut faults = FaultPlan::new();
        for skip in [1, 0, 1] {
            faults.queue_after(LinkOp::Connect, skip, LinkEffect::OtherDevice);
        }
        let c = clock.clone();
        let inner = MemoryConnector::new(clock.clone(), faults, move |_| {
            let mut link = MemoryLink::new(c.clone(), properties, FaultPlan::new());
            link.set_fingerprint(device);
            link
        });
        let mut bound = BoundConnector::new(inner, None);
        assert!(bound.connect(Wait::NoWait).is_ok());
        // Nameless devices cannot be bound, so bind to a name that is known.
        bound.bind(mine);
        let mut outcome = || bound.connect(Wait::NoWait).map(|l| l.fingerprint());
        for _ in 0..2 {
            assert!(outcome() == Err(ConnectError::IdentityChanged));
        }
        if device == mine {
            // The original is back.
            assert!(outcome() == Ok(mine));
            assert!(outcome() == Err(ConnectError::IdentityChanged));
            assert!(outcome() == Ok(mine));
        } else {
            // A device without a name never satisfies a binding: a visible,
            // lasting refusal until a person forgets the binding.
            for _ in 0..3 {
                assert!(outcome() == Err(ConnectError::IdentityChanged));
            }
            bound.bind(None);
            assert!(bound.connect(Wait::NoWait).is_ok());
        }
    }
}

/// A packet link that can name its device, as a real BLE adapter would.
struct NamedPackets(MemoryPacketLink, Fingerprint);
impl Identified for NamedPackets {
    fn fingerprint(&self) -> Option<Fingerprint> {
        Some(self.1)
    }
}
impl PacketLink for NamedPackets {
    fn max_payload(&self) -> usize {
        self.0.max_payload()
    }
    fn send(&mut self, packet: &[u8], wait: Wait) -> Result<(), LinkError> {
        self.0.send(packet, wait)
    }
    fn recv(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError> {
        self.0.recv(buf, wait)
    }
    fn properties(&self) -> LinkProperties {
        self.0.properties()
    }
    fn close(&mut self) -> Result<(), LinkError> {
        self.0.close()
    }
}

/// Makes one link per listed device id.
struct Listed<L, F: FnMut(u8) -> L>(std::vec::IntoIter<u8>, F);
impl<L, F: FnMut(u8) -> L> Connector for Listed<L, F> {
    type Link = L;
    fn connect(&mut self, _: Wait) -> Result<L, ConnectError> {
        let id = self.0.next().ok_or(ConnectError::NotFound)?;
        Ok((self.1)(id))
    }
}

fn swap_is_refused<L: ByteLink + Identified>(make: impl FnMut(u8) -> L) {
    let mut bound = BoundConnector::new(
        Listed(vec![1, 2, 1].into_iter(), make),
        Some(Fingerprint([1; 32])),
    );
    let mut link = bound.connect(Wait::NoWait).unwrap();
    link.write(b"ok", Wait::NoWait).unwrap();
    assert_eq!(
        bound.connect(Wait::NoWait).err(),
        Some(ConnectError::IdentityChanged)
    );
    assert!(bound.connect(Wait::NoWait).is_ok());
}

const PROPERTIES: LinkProperties = LinkProperties {
    direction: Direction::Bidirectional,
    duplex: Duplex::Half,
    delivery: Delivery::Acked,
    epoch: 1,
};

#[test]
fn boxed_links_and_packet_streams_can_be_bound() {
    swap_is_refused(|id| {
        let mut link = MemoryLink::new(SimClock::new(), PROPERTIES, FaultPlan::new());
        link.set_fingerprint(Some(Fingerprint([id; 32])));
        Box::new(link)
    });
    swap_is_refused(|id| {
        let inner = MemoryPacketLink::new(SimClock::new(), PROPERTIES, 4, FaultPlan::new());
        PacketStream::new(NamedPackets(inner, Fingerprint([id; 32]))).unwrap()
    });
}

#[test]
fn pinning_takes_the_first_named_device_and_no_other() {
    let devices = |ids: Vec<u8>| {
        Listed(ids.into_iter(), |id| {
            let mut link = MemoryLink::new(SimClock::new(), PROPERTIES, FaultPlan::new());
            link.set_fingerprint((id != 0).then_some(Fingerprint([id; 32])));
            link
        })
    };
    // Without pinning, an unbound connector follows every change.
    let mut loose = BoundConnector::new(devices(vec![1, 0, 2]), None);
    for _ in 0..3 {
        assert!(loose.connect(Wait::NoWait).is_ok());
    }
    let mut bound = BoundConnector::pin_first(devices(vec![0, 1, 2, 1, 2]));
    let outcome = |bound: &mut BoundConnector<_>| {
        Connector::connect(bound, Wait::NoWait).map(|l: MemoryLink| l.fingerprint())
    };
    let named = |id| Ok(Some(Fingerprint([id; 32])));
    // A nameless device cannot be pinned, so it is refused.
    assert!(outcome(&mut bound) == Err(ConnectError::IdentityChanged));
    assert!(bound.seen().is_none());
    assert!(outcome(&mut bound) == named(1));
    assert!(outcome(&mut bound) == Err(ConnectError::IdentityChanged));
    assert!(outcome(&mut bound) == named(1));
    // A person forgets the device: the next one is pinned.
    bound.bind(None);
    assert!(outcome(&mut bound) == named(2));
}
