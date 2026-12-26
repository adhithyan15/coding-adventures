//! Port 1: what `device-link`'s fake does not do.
//!
//! [`MemoryLink`] already injects timeouts, partial writes, disconnects after
//! any byte, busy, slow, short and empty reads. A printer can also *say*
//! wrong things, and a host can report errors the memory link never invents.
//! [`FakeLink`] wraps a `MemoryLink` and adds both.
//!
//! | [`ReplyEffect`] | what the printer's reply becomes |
//! |-----------------|----------------------------------|
//! | `Garbage`       | the same length of nonsense      |
//! | `Truncated`     | only its first `keep` bytes      |
//! | `Duplicated`    | said twice                       |
//! | `Reordered`     | held until after the next reply  |
//! | `Late`          | readable only after a delay      |
//! | `Endless`       | repeated for as long as you read |

use alloc::vec::Vec;
use core::time::Duration;

use device_link::fake::{LinkEffect, LinkOp, MemoryLink};
use device_link::{
    ByteLink, ConnectError, Connector, LinkError, LinkProperties, Progress, WriteError,
};
use fault_plan::FaultPlan;
use mono_clock::{MonoClock, SimClock, Ticks, Wait};

/// The bytes of an endless reply handed out per refill.
pub const ENDLESS_CHUNK: usize = 4096;

/// The most late replies a fake holds.
const MAX_LATE: usize = 1024;

/// What can happen to one reply.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReplyEffect {
    Garbage,
    Truncated { keep: usize },
    Duplicated,
    Reordered,
    Late(Duration),
    Endless,
}

/// A printer's end of a byte stream.
pub struct FakeLink {
    inner: MemoryLink,
    clock: SimClock,
    replies: FaultPlan<(), ReplyEffect>,
    held: Vec<u8>,
    late: Vec<(Ticks, Vec<u8>)>,
    endless: Vec<u8>,
    forced: Option<LinkError>,
}

impl FakeLink {
    pub fn new(
        clock: SimClock,
        properties: LinkProperties,
        faults: FaultPlan<LinkOp, LinkEffect>,
    ) -> Self {
        FakeLink {
            inner: MemoryLink::new(clock.clone(), properties, faults),
            clock,
            replies: FaultPlan::new(),
            held: Vec::new(),
            late: Vec::new(),
            endless: Vec::new(),
            forced: None,
        }
    }

    /// The memory link underneath, for its faults and its byte log.
    pub fn inner_mut(&mut self) -> &mut MemoryLink {
        &mut self.inner
    }

    /// Every byte the printer received, in order.
    pub fn written(&self) -> &[u8] {
        self.inner.written()
    }

    /// Aims a fault at the next reply.
    pub fn next_reply(&mut self, effect: ReplyEffect) {
        self.replies.queue((), effect);
    }

    /// The next `read` or `write` fails with `error`, moving nothing. This is
    /// how every [`LinkError`] can be produced, including those a memory has
    /// no reason to invent. `Disconnected` and `Closed` are final, as DIO00
    /// part B requires: the link stays dead and only a `Connector` helps.
    /// A link that is already dead ignores this.
    pub fn fail_next(&mut self, error: LinkError) {
        self.forced = Some(error);
    }

    /// The forced error due now, having done to the link what it means.
    fn take_forced(&mut self) -> Option<LinkError> {
        let error = self.forced.take()?;
        if !self.inner.is_open() {
            // The dead link's own answer wins over the script.
            return None;
        }
        match error {
            LinkError::Disconnected if flawed!(forced_death_ignored) => {}
            LinkError::Disconnected => self.inner.disconnect(),
            // Closing a memory link with no close fault cannot fail.
            LinkError::Closed => {
                let _ = self.inner.close();
            }
            _ => {}
        }
        Some(error)
    }

    /// The printer says `bytes`.
    pub fn reply(&mut self, bytes: &[u8]) {
        match self.replies.next(()) {
            None => self.inner.push_incoming(bytes),
            Some(ReplyEffect::Garbage) => {
                let junk: Vec<u8> = bytes.iter().map(|b| !b ^ 0x5a).collect();
                self.inner.push_incoming(&junk);
            }
            Some(ReplyEffect::Truncated { keep }) => {
                self.inner.push_incoming(&bytes[..keep.min(bytes.len())]);
            }
            Some(ReplyEffect::Duplicated) => {
                self.inner.push_incoming(bytes);
                self.inner.push_incoming(bytes);
            }
            Some(ReplyEffect::Reordered) => {
                self.held.extend_from_slice(bytes);
                return;
            }
            Some(ReplyEffect::Late(by)) => {
                if self.late.len() < MAX_LATE {
                    let at = self.clock.now().saturating_add(by);
                    self.late.push((at, bytes.to_vec()));
                }
                return;
            }
            Some(ReplyEffect::Endless) => self.endless = bytes.to_vec(),
        }
        // Anything held back now arrives, behind what was said after it.
        let held = core::mem::take(&mut self.held);
        self.inner.push_incoming(&held);
    }

    /// Moves what is due onto the wire.
    fn deliver(&mut self) {
        let now = self.clock.now();
        let mut i = 0;
        while i < self.late.len() {
            if self.late[i].0 <= now {
                let (_, bytes) = self.late.remove(i);
                self.inner.push_incoming(&bytes);
            } else {
                i += 1;
            }
        }
        if !self.endless.is_empty() {
            while self.inner.unread() < ENDLESS_CHUNK {
                self.inner.push_incoming(&self.endless);
            }
        }
    }
}

impl ByteLink for FakeLink {
    fn write(&mut self, data: &[u8], wait: Wait) -> Result<(), WriteError> {
        if let Some(error) = self.take_forced() {
            return Err(WriteError {
                error,
                progress: Progress::Exact(0),
            });
        }
        self.inner.write(data, wait)
    }

    fn read(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError> {
        if let Some(error) = self.take_forced() {
            return Err(error);
        }
        self.deliver();
        self.inner.read(buf, wait)
    }

    fn properties(&self) -> LinkProperties {
        self.inner.properties()
    }

    fn close(&mut self) -> Result<(), LinkError> {
        self.inner.close()
    }
}

/// A different device may answer where the old one was.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IdentityEffect {
    /// Another device takes its place, from this connection on.
    Swapped(u8),
    /// The attempt fails with this error.
    Fail(ConnectError),
}

/// Connects to a fake printer. Each link greets with one byte naming the
/// device behind it, and has a larger epoch than the last, so both a
/// re-enumeration and a swapped device can be seen and tested.
pub struct FakeConnector {
    clock: SimClock,
    properties: LinkProperties,
    plan: FaultPlan<(), IdentityEffect>,
    device: u8,
    epoch: u32,
}

impl FakeConnector {
    pub fn new(clock: SimClock, properties: LinkProperties) -> Self {
        FakeConnector {
            clock,
            properties,
            plan: FaultPlan::new(),
            device: 1,
            epoch: 0,
        }
    }

    /// Aims a fault at the next connection attempt.
    pub fn inject(&mut self, effect: IdentityEffect) {
        self.plan.queue((), effect);
    }
}

impl Connector for FakeConnector {
    type Link = FakeLink;

    fn connect(&mut self, wait: Wait) -> Result<FakeLink, ConnectError> {
        if wait.is_expired(self.clock.now()) {
            return Err(ConnectError::Timeout);
        }
        match self.plan.next(()) {
            Some(IdentityEffect::Fail(error)) => {
                if flawed!(epochs_restart) {
                    self.epoch = 0;
                }
                return Err(error);
            }
            Some(IdentityEffect::Swapped(device)) => self.device = device,
            None => {}
        }
        self.epoch = self.epoch.checked_add(1).ok_or(ConnectError::Unsupported)?;
        let mut properties = self.properties;
        properties.epoch = self.epoch;
        let mut link = FakeLink::new(self.clock.clone(), properties, FaultPlan::new());
        link.reply(&[self.device]);
        Ok(link)
    }
}
