//! In-memory links that misbehave on demand.
//!
//! Each fake holds a [`FaultPlan`] and asks it before every operation, and a
//! [`SimClock`] on which all waiting happens, so a test with deadlines runs
//! instantly and the same way every time.
//!
//! | Effect | write / send | read / recv |
//! |---|---|---|
//! | `Timeout` | nothing sent; time runs to the deadline | the same |
//! | `Partial` | `accept` bytes, then `Timeout` (a packet: none) | no effect |
//! | `Disconnect` | `after` bytes, then dead | up to `after` bytes, then dead |
//! | `Busy`, `Os` | error, nothing moved | error, nothing moved |
//! | `AccessDenied`, `Protocol` | error, nothing moved | error, nothing moved |
//! | `Slow` | time passes; past the deadline it is `Timeout` | the same |
//! | `ZeroLength` | no effect | `Ok(0)` |
//! | `Short` | no effect | at most `max` bytes (packet: no effect) |
//! | `DropPacket` | packet link: "sent", but vanishes | packet link: one lost |
//! | `DuplicatePacket` | packet link: arrives twice | packet link: delivered twice |
//! | `Overclaim` | no effect | packet link: a length longer than the buffer |
//!
//! `connect` takes `Timeout`, `Busy`, `Os`, `Slow`, `AccessDenied`,
//! `Disconnect` (not found) and two faults of its own: `IdentityChanged`, the
//! connector saying so itself, and `OtherDevice`, a swap nobody announces,
//! which only a [`BoundConnector`](crate::BoundConnector) notices.

use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::time::Duration;

use fault_plan::FaultPlan;
use mono_clock::{MonoClock, SimClock, Wait};

use crate::{
    ByteLink, ConnectError, Connector, Direction, Fingerprint, Identified, LinkError,
    LinkProperties, PacketLink, Progress, WriteError,
};

/// The most bytes a fake keeps in one direction.
pub const CAPACITY: usize = 32 * 1024 * 1024;
/// The most packets a fake packet link keeps.
pub const MAX_PACKETS: usize = 1 << 16;

/// The operations a fault can be aimed at.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LinkOp {
    Write,
    Read,
    Send,
    Recv,
    Close,
    Connect,
}

/// What going wrong means. See the module table.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LinkEffect {
    Timeout,
    Partial {
        accept: usize,
    },
    Disconnect {
        after: usize,
    },
    Busy,
    Slow(Duration),
    ZeroLength,
    Short {
        max: usize,
    },
    DropPacket,
    DuplicatePacket,
    Os(i64),
    /// The host no longer allows this.
    AccessDenied,
    /// The other end broke the transport's rules.
    Protocol,
    /// `connect` only: a device answered, but not the expected one.
    IdentityChanged,
    /// `connect` only: a link to a device with another fingerprint.
    OtherDevice,
    /// Packet `recv` only: claims more bytes than the buffer holds.
    Overclaim,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum State {
    Open,
    Disconnected,
    Closed,
}

impl State {
    fn check(self) -> Result<(), LinkError> {
        match self {
            State::Open => Ok(()),
            State::Disconnected => Err(LinkError::Disconnected),
            State::Closed => Err(LinkError::Closed),
        }
    }
}

/// What the fakes share: state, clock and the plan.
struct Core {
    state: State,
    clock: SimClock,
    properties: LinkProperties,
    faults: FaultPlan<LinkOp, LinkEffect>,
}

impl Core {
    fn new(
        clock: SimClock,
        properties: LinkProperties,
        faults: FaultPlan<LinkOp, LinkEffect>,
    ) -> Self {
        Core {
            state: State::Open,
            clock,
            properties,
            faults,
        }
    }

    /// Time passes until the deadline, if there is one.
    fn run_out(&self, wait: Wait) {
        if let Wait::Until(t) = wait {
            self.clock.advance(t.saturating_since(self.clock.now()));
        }
    }

    /// The part every operation shares: dead link, past deadline, then the
    /// faults that mean the same for all of them. `Ok(Some(effect))` is left
    /// for the operation to interpret.
    fn start(&mut self, op: LinkOp, wait: Wait) -> Result<Option<LinkEffect>, LinkError> {
        self.state.check()?;
        if wait.is_expired(self.clock.now()) {
            return Err(LinkError::Timeout);
        }
        match self.faults.next(op) {
            Some(LinkEffect::Timeout) => {
                self.run_out(wait);
                Err(LinkError::Timeout)
            }
            Some(LinkEffect::Busy) => Err(LinkError::Busy),
            Some(LinkEffect::Os(code)) => Err(LinkError::Os(code)),
            Some(LinkEffect::AccessDenied) => Err(LinkError::AccessDenied),
            Some(LinkEffect::Protocol) => Err(LinkError::Protocol),
            Some(LinkEffect::Slow(by)) => {
                // A non-blocking attempt cannot take long: it just fails.
                if wait == Wait::NoWait {
                    return Err(LinkError::Timeout);
                }
                self.clock.advance(by);
                if wait.is_expired(self.clock.now()) {
                    Err(LinkError::Timeout)
                } else {
                    Ok(None)
                }
            }
            other => Ok(other),
        }
    }

    /// Nothing to read: wait it out, or say so at once.
    fn nothing_yet(&self, wait: Wait) -> Result<usize, LinkError> {
        match wait {
            Wait::NoWait => Ok(0),
            Wait::Until(_) => {
                self.run_out(wait);
                Err(LinkError::Timeout)
            }
        }
    }

    fn close(&mut self) -> Result<(), LinkError> {
        if self.state == State::Closed {
            return Ok(());
        }
        let effect = self.faults.next(LinkOp::Close);
        self.state = State::Closed;
        match effect {
            Some(LinkEffect::Timeout) => Err(LinkError::Timeout),
            Some(LinkEffect::Os(code)) => Err(LinkError::Os(code)),
            Some(LinkEffect::AccessDenied) => Err(LinkError::AccessDenied),
            Some(LinkEffect::Protocol) => Err(LinkError::Protocol),
            _ => Ok(()),
        }
    }
}

/// A byte stream in memory.
pub struct MemoryLink {
    core: Core,
    incoming: VecDeque<u8>,
    written: Vec<u8>,
    fingerprint: Option<Fingerprint>,
}

impl MemoryLink {
    pub fn new(
        clock: SimClock,
        properties: LinkProperties,
        faults: FaultPlan<LinkOp, LinkEffect>,
    ) -> Self {
        MemoryLink {
            core: Core::new(clock, properties, faults),
            incoming: VecDeque::new(),
            written: Vec::new(),
            fingerprint: None,
        }
    }

    /// Which device this link says is on the other end.
    pub fn set_fingerprint(&mut self, fingerprint: Option<Fingerprint>) {
        self.fingerprint = fingerprint;
    }

    /// Bytes the "device" says. Anything beyond [`CAPACITY`] is dropped.
    pub fn push_incoming(&mut self, bytes: &[u8]) {
        let room = CAPACITY.saturating_sub(self.incoming.len());
        self.incoming.extend(bytes.iter().take(room));
    }

    /// Every byte that reached the other end, in order.
    pub fn written(&self) -> &[u8] {
        &self.written
    }

    /// Bytes pushed and not yet read.
    pub fn unread(&self) -> usize {
        self.incoming.len()
    }

    pub fn faults(&self) -> &FaultPlan<LinkOp, LinkEffect> {
        &self.core.faults
    }

    /// For a scripted device that decides a fault as it goes.
    pub fn faults_mut(&mut self) -> &mut FaultPlan<LinkOp, LinkEffect> {
        &mut self.core.faults
    }

    /// The device goes away (power off, cable out).
    pub fn disconnect(&mut self) {
        if self.core.state == State::Open {
            self.core.state = State::Disconnected;
        }
    }

    pub fn is_open(&self) -> bool {
        self.core.state == State::Open
    }

    /// Appends the first `n` bytes of `data`, as far as there is room.
    fn keep(&mut self, data: &[u8], n: usize) -> usize {
        let n = n.min(data.len()).min(CAPACITY - self.written.len());
        self.written.extend_from_slice(&data[..n]);
        n
    }

    fn take(&mut self, buf: &mut [u8], cap: usize) -> usize {
        let n = buf.len().min(cap).min(self.incoming.len());
        for (to, from) in buf.iter_mut().zip(self.incoming.drain(..n)) {
            *to = from;
        }
        n
    }
}

impl ByteLink for MemoryLink {
    fn write(&mut self, data: &[u8], wait: Wait) -> Result<(), WriteError> {
        let effect = self
            .core
            .start(LinkOp::Write, wait)
            .map_err(WriteError::nothing_sent)?;
        match effect {
            Some(LinkEffect::Partial { accept }) => {
                let n = self.keep(data, accept);
                self.core.run_out(wait);
                Err(WriteError {
                    error: LinkError::Timeout,
                    progress: Progress::Exact(n),
                })
            }
            Some(LinkEffect::Disconnect { after }) => {
                let n = self.keep(data, after);
                self.core.state = State::Disconnected;
                Err(WriteError {
                    error: LinkError::Disconnected,
                    progress: Progress::AtLeast(n),
                })
            }
            _ => {
                if data.len() > CAPACITY - self.written.len() {
                    return Err(WriteError::nothing_sent(LinkError::TooLarge));
                }
                self.written.extend_from_slice(data);
                Ok(())
            }
        }
    }

    fn read(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError> {
        self.core.state.check()?;
        if self.core.properties.direction == Direction::WriteOnly {
            return Err(LinkError::Unsupported);
        }
        if buf.is_empty() {
            return Ok(0);
        }
        let mut cap = buf.len();
        match self.core.start(LinkOp::Read, wait)? {
            Some(LinkEffect::ZeroLength) => return Ok(0),
            Some(LinkEffect::Short { max }) => cap = cap.min(max),
            Some(LinkEffect::Disconnect { after }) => {
                self.core.state = State::Disconnected;
                return match self.take(buf, after) {
                    0 => Err(LinkError::Disconnected),
                    n => Ok(n),
                };
            }
            _ => {}
        }
        if self.incoming.is_empty() {
            return self.core.nothing_yet(wait);
        }
        Ok(self.take(buf, cap))
    }

    fn properties(&self) -> LinkProperties {
        self.core.properties
    }

    fn close(&mut self) -> Result<(), LinkError> {
        self.core.close()
    }
}

impl Identified for MemoryLink {
    fn fingerprint(&self) -> Option<Fingerprint> {
        self.fingerprint
    }
}

/// A packet link in memory.
pub struct MemoryPacketLink {
    core: Core,
    max_payload: usize,
    incoming: VecDeque<Vec<u8>>,
    sent: Vec<Vec<u8>>,
    sent_bytes: usize,
    incoming_bytes: usize,
}

impl MemoryPacketLink {
    /// `max_payload` below 1 counts as 1.
    pub fn new(
        clock: SimClock,
        properties: LinkProperties,
        max_payload: usize,
        faults: FaultPlan<LinkOp, LinkEffect>,
    ) -> Self {
        MemoryPacketLink {
            core: Core::new(clock, properties, faults),
            max_payload: max_payload.max(1),
            incoming: VecDeque::new(),
            sent: Vec::new(),
            sent_bytes: 0,
            incoming_bytes: 0,
        }
    }

    /// One packet from the "device". Returns false (and drops it) if it is
    /// longer than `max_payload` or there is no room.
    pub fn push_incoming_packet(&mut self, packet: &[u8]) -> bool {
        let fits = packet.len() <= self.max_payload
            && self.incoming.len() < MAX_PACKETS
            && packet.len() <= CAPACITY - self.incoming_bytes;
        if fits {
            self.incoming_bytes += packet.len();
            self.incoming.push_back(packet.to_vec());
        }
        fits
    }

    /// The packets the peer received, in order.
    pub fn sent(&self) -> &[Vec<u8>] {
        &self.sent
    }

    pub fn faults(&self) -> &FaultPlan<LinkOp, LinkEffect> {
        &self.core.faults
    }

    fn deliver(&mut self, packet: &[u8]) -> Result<(), LinkError> {
        if self.sent.len() >= MAX_PACKETS || packet.len() > CAPACITY - self.sent_bytes {
            return Err(LinkError::TooLarge);
        }
        self.sent_bytes += packet.len();
        self.sent.push(packet.to_vec());
        Ok(())
    }
}

impl PacketLink for MemoryPacketLink {
    fn max_payload(&self) -> usize {
        self.max_payload
    }

    fn send(&mut self, packet: &[u8], wait: Wait) -> Result<(), LinkError> {
        self.core.state.check()?;
        if packet.len() > self.max_payload {
            return Err(LinkError::TooLarge);
        }
        match self.core.start(LinkOp::Send, wait)? {
            Some(LinkEffect::Partial { .. }) => {
                self.core.run_out(wait);
                Err(LinkError::Timeout)
            }
            Some(LinkEffect::Disconnect { after }) => {
                // A packet goes whole or not at all.
                if after >= packet.len() {
                    self.deliver(packet)?;
                }
                self.core.state = State::Disconnected;
                Err(LinkError::Disconnected)
            }
            Some(LinkEffect::DropPacket) => Ok(()),
            Some(LinkEffect::DuplicatePacket) => {
                self.deliver(packet)?;
                self.deliver(packet)
            }
            _ => self.deliver(packet),
        }
    }

    fn recv(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError> {
        self.core.state.check()?;
        if self.core.properties.direction == Direction::WriteOnly {
            return Err(LinkError::Unsupported);
        }
        if buf.len() < self.max_payload {
            return Err(LinkError::TooLarge);
        }
        let mut again = false;
        match self.core.start(LinkOp::Recv, wait)? {
            Some(LinkEffect::ZeroLength) => return Ok(0),
            Some(LinkEffect::Disconnect { .. }) => {
                self.core.state = State::Disconnected;
                return Err(LinkError::Disconnected);
            }
            Some(LinkEffect::DropPacket) => {
                if let Some(lost) = self.incoming.pop_front() {
                    self.incoming_bytes -= lost.len();
                }
            }
            Some(LinkEffect::DuplicatePacket) => again = true,
            Some(LinkEffect::Overclaim) => return Ok(buf.len().saturating_add(1)),
            _ => {}
        }
        let Some(packet) = self.incoming.pop_front() else {
            return self.core.nothing_yet(wait);
        };
        buf[..packet.len()].copy_from_slice(&packet);
        let n = packet.len();
        if again {
            self.incoming.push_front(packet);
        } else {
            self.incoming_bytes -= n;
        }
        Ok(n)
    }

    fn properties(&self) -> LinkProperties {
        self.core.properties
    }

    fn close(&mut self) -> Result<(), LinkError> {
        self.core.close()
    }
}

/// Hands out [`MemoryLink`]s with increasing epochs.
///
/// The `make` closure builds each link (its faults and what the device will
/// say); the connector stamps the epoch on it.
pub struct MemoryConnector<F: FnMut(u32) -> MemoryLink> {
    clock: SimClock,
    faults: FaultPlan<LinkOp, LinkEffect>,
    make: F,
    last_epoch: u32,
}

impl<F: FnMut(u32) -> MemoryLink> MemoryConnector<F> {
    pub fn new(clock: SimClock, faults: FaultPlan<LinkOp, LinkEffect>, make: F) -> Self {
        MemoryConnector {
            clock,
            faults,
            make,
            last_epoch: 0,
        }
    }

    /// Starts counting after `epoch` (to test exhaustion).
    pub fn starting_after(mut self, epoch: u32) -> Self {
        self.last_epoch = epoch;
        self
    }
}

impl<F: FnMut(u32) -> MemoryLink> Connector for MemoryConnector<F> {
    type Link = MemoryLink;

    fn connect(&mut self, wait: Wait) -> Result<MemoryLink, ConnectError> {
        if wait.is_expired(self.clock.now()) {
            return Err(ConnectError::Timeout);
        }
        let mut swapped = false;
        match self.faults.next(LinkOp::Connect) {
            Some(LinkEffect::Timeout) => {
                if let Wait::Until(t) = wait {
                    self.clock.advance(t.saturating_since(self.clock.now()));
                }
                return Err(ConnectError::Timeout);
            }
            Some(LinkEffect::Busy) => return Err(ConnectError::Busy),
            Some(LinkEffect::Os(code)) => return Err(ConnectError::Os(code)),
            Some(LinkEffect::AccessDenied) => return Err(ConnectError::AccessDenied),
            Some(LinkEffect::IdentityChanged) => return Err(ConnectError::IdentityChanged),
            Some(LinkEffect::OtherDevice) => swapped = true,
            Some(LinkEffect::Disconnect { .. }) => return Err(ConnectError::NotFound),
            Some(LinkEffect::Slow(by)) => {
                if wait == Wait::NoWait {
                    return Err(ConnectError::Timeout);
                }
                self.clock.advance(by);
                if wait.is_expired(self.clock.now()) {
                    return Err(ConnectError::Timeout);
                }
            }
            _ => {}
        }
        // Never reuse an epoch: refuse once the numbers run out.
        let epoch = self
            .last_epoch
            .checked_add(1)
            .ok_or(ConnectError::Unsupported)?;
        let mut link = (self.make)(epoch);
        link.core.properties.epoch = epoch;
        if swapped {
            // Any value unlike the one the device would have given.
            let mut other = link.fingerprint.map_or([0; 32], |f| f.0);
            other[0] ^= 0xff;
            link.fingerprint = Some(Fingerprint(other));
        }
        self.last_epoch = epoch;
        Ok(link)
    }
}
