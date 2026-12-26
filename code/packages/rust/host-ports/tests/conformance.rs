//! Every fake passes its port's suite. That each suite fails a broken adapter
//! is `negative_controls.rs`.

use std::cell::RefCell;
use std::rc::Rc;

use host_ports::conformance::{self, Peer};
use host_ports::fake::*;
use host_ports::*;
use mono_clock::SimClock;

fn props() -> LinkProperties {
    LinkProperties {
        direction: Direction::Bidirectional,
        duplex: Duplex::Full,
        delivery: device_link::Delivery::Acked,
        epoch: 1,
    }
}

/// The fakes keep the device's end inside the link.
struct InLink;

impl Peer<MemoryLink> for InLink {
    fn say(&mut self, link: &mut MemoryLink, bytes: &[u8]) {
        link.push_incoming(bytes);
    }
    fn heard(&mut self, link: &mut MemoryLink) -> Vec<u8> {
        link.written().to_vec()
    }
}

impl Peer<FakeLink> for InLink {
    fn say(&mut self, link: &mut FakeLink, bytes: &[u8]) {
        link.reply(bytes);
    }
    fn heard(&mut self, link: &mut FakeLink) -> Vec<u8> {
        link.written().to_vec()
    }
}

/// A second handle on one fake store, as a restarted program would get.
struct Shared<T>(Rc<RefCell<T>>);

impl SecretStore for Shared<FakeSecrets> {
    fn load(&mut self, s: Slot) -> Result<Option<Secret>, SecretError> {
        self.0.borrow_mut().load(s)
    }
    fn save(&mut self, s: Slot, v: &Secret) -> Result<(), SecretError> {
        self.0.borrow_mut().save(s, v)
    }
    fn delete(&mut self, s: Slot) -> Result<(), SecretError> {
        self.0.borrow_mut().delete(s)
    }
}

impl JournalStore for Shared<FakeJournal> {
    fn load(&mut self) -> Result<Vec<u8>, JournalError> {
        self.0.borrow_mut().load()
    }
    fn append(&mut self, b: &[u8]) -> Result<(), JournalError> {
        self.0.borrow_mut().append(b)
    }
    fn replace(&mut self, b: &[u8]) -> Result<(), JournalError> {
        self.0.borrow_mut().replace(b)
    }
    fn truncate(&mut self, n: usize) -> Result<(), JournalError> {
        self.0.borrow_mut().truncate(n)
    }
}

#[test]
fn byte_link_fakes_pass() {
    let clock = SimClock::new();
    let mut memory = MemoryLink::new(clock.clone(), props(), Default::default());
    assert_eq!(
        conformance::byte_link(&mut memory, &mut InLink, &clock),
        Ok(())
    );
    let mut fake = FakeLink::new(clock.clone(), props(), Default::default());
    assert_eq!(
        conformance::byte_link(&mut fake, &mut InLink, &clock),
        Ok(())
    );
    // A link that only sends is held to the write-only rules instead.
    let mut one_way = props();
    one_way.direction = Direction::WriteOnly;
    let mut memory = MemoryLink::new(clock.clone(), one_way, Default::default());
    assert_eq!(
        conformance::byte_link(&mut memory, &mut InLink, &clock),
        Ok(())
    );
}

#[test]
fn connector_fakes_pass() {
    let clock = SimClock::new();
    clock.advance(std::time::Duration::from_secs(1));
    let mut fake = FakeConnector::new(clock.clone(), props());
    assert_eq!(conformance::connector(&mut fake, &clock), Ok(()));
    let c = clock.clone();
    let mut memory = MemoryConnector::new(clock.clone(), Default::default(), move |_| {
        MemoryLink::new(c.clone(), props(), Default::default())
    });
    assert_eq!(conformance::connector(&mut memory, &clock), Ok(()));
}

#[test]
fn the_http_fake_passes() {
    let clock = SimClock::new();
    let mut http = FakeHttp::new(clock.clone(), Box::new(conformance::fake_server));
    assert_eq!(
        conformance::http(&mut http, "https://x.test", &clock),
        Ok(())
    );
}

#[test]
fn the_store_fakes_pass() {
    let secrets = Rc::new(RefCell::new(FakeSecrets::new()));
    assert_eq!(
        conformance::secret_store(|| Shared(secrets.clone())),
        Ok(())
    );
    let journal = Rc::new(RefCell::new(FakeJournal::new()));
    assert_eq!(
        conformance::journal_store(|| Shared(journal.clone())),
        Ok(())
    );
}

#[test]
fn the_time_and_randomness_fakes_pass() {
    let sim = SimClock::new();
    let clock = FakeClock::new(sim.clone());
    let mut pacer = sim.clone();
    assert_eq!(conformance::clock(&clock, &mut pacer), Ok(()));
    let wall = FakeWallClock::new(1_700_000_000);
    assert_eq!(conformance::wall_clock(&wall), Ok(()));
    assert_eq!(conformance::entropy(&mut FakeEntropy::new()), Ok(()));
}

#[test]
fn the_facts_fake_passes() {
    let mut facts = FakeFacts::new(DeviceFacts::default(), vec![UsbFacts::default()]);
    assert_eq!(conformance::hardware_facts(&mut facts), Ok(()));
}

/// A link may hand over a reply a byte at a time and still conform.
#[test]
fn a_link_that_reads_one_byte_at_a_time_conforms() {
    struct Trickle(MemoryLink);
    impl ByteLink for Trickle {
        fn write(&mut self, data: &[u8], wait: Wait) -> Result<(), WriteError> {
            self.0.write(data, wait)
        }
        fn read(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError> {
            let one = buf.len().min(1);
            self.0.read(&mut buf[..one], wait)
        }
        fn properties(&self) -> LinkProperties {
            self.0.properties()
        }
        fn close(&mut self) -> Result<(), LinkError> {
            self.0.close()
        }
    }
    struct Far;
    impl host_ports::conformance::Peer<Trickle> for Far {
        fn say(&mut self, link: &mut Trickle, bytes: &[u8]) {
            link.0.push_incoming(bytes);
        }
        fn heard(&mut self, link: &mut Trickle) -> Vec<u8> {
            link.0.written().to_vec()
        }
    }
    let clock = mono_clock::SimClock::new();
    let properties = LinkProperties {
        direction: Direction::Bidirectional,
        duplex: Duplex::Full,
        delivery: device_link::Delivery::Acked,
        epoch: 1,
    };
    let mut link = Trickle(MemoryLink::new(
        clock.clone(),
        properties,
        Default::default(),
    ));
    assert_eq!(
        host_ports::conformance::byte_link(&mut link, &mut Far, &clock),
        Ok(())
    );
}
