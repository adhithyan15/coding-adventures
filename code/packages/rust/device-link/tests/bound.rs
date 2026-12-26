//! A bound connector takes its own device and no other.

use device_link::fake::{MemoryConnector, MemoryLink};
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
