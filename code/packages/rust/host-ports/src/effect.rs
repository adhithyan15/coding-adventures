//! The effect twin of every port call, and the driver that performs them.
//!
//! Each trait method has one [`PortCall`] variant with the same fields, and
//! one [`PortResult`] variant with the same result. Waiting is not an effect:
//! a machine asks for it with `Outbox::wake_at`.
//!
//! ## Deadlines
//!
//! A [`PortRequest`] is a [`Timed`] effect. [`run_blocking`] never performs one
//! whose deadline has been reached, and a call that returns late is not handed
//! over as a result: the machine gets `Lapsed::InDoubt`, with the late result
//! as evidence. Nothing is performed again unless the machine asks, and a
//! machine does not ask on its own for a call that may have happened. A late
//! `Connect` still leaves its link open in [`Ports`]; close it with
//! [`PortCall::CloseLink`].
//!
//! Every [`PortRequest`] carries a deadline, so a shell performing it has one
//! for every port. The link, connect and HTTP traits take it as a [`Wait`];
//! the storage, randomness and fact calls are local and their traits have no
//! place for it, so the blocking driver runs them to completion.

use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use device_link::{ByteLink, ConnectError, Connector, LinkError, LinkProperties, WriteError};
use effect_machine::{Driver, EffectId, End, Machine, Outbox, Timed};
use mono_clock::{Ticks, Wait};

use crate::{
    Clock, DeviceFacts, Entropy, EntropyError, FactsError, HardwareFacts, HttpError, HttpRequest,
    HttpResponse, HttpTransport, JournalError, JournalStore, Pacer, Secret, SecretError,
    SecretStore, Slot, UsbFacts, WallClock,
};

/// The largest single read the driver will make room for.
pub const MAX_READ: usize = 1 << 20;
/// The most random bytes one effect may ask for.
pub const MAX_RANDOM: usize = 1024;

/// Bytes that moved, shown by `Debug` only as a count: a device's reply can
/// carry its serial number, and a journal or a print job carries whatever the
/// application put in it.
struct Count(usize);

impl fmt::Debug for Count {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} bytes", self.0)
    }
}

fn hidden(f: &mut fmt::Formatter<'_>, name: &str, bytes: &[u8]) -> fmt::Result {
    let mut shown = f.debug_tuple(name);
    if flawed!(debug_shows_device_bytes) {
        return shown.field(&bytes).finish();
    }
    shown.field(&Count(bytes.len())).finish()
}

/// One port call, as data.
#[derive(Clone, PartialEq, Eq)]
pub enum PortCall {
    /// A new link; any old one is closed first.
    Connect,
    Write {
        bytes: Vec<u8>,
    },
    Read {
        max: usize,
    },
    CloseLink,
    Http {
        request: HttpRequest,
    },
    SecretLoad {
        slot: Slot,
    },
    SecretSave {
        slot: Slot,
        value: Secret,
    },
    SecretDelete {
        slot: Slot,
    },
    JournalLoad,
    JournalAppend {
        bytes: Vec<u8>,
    },
    JournalReplace {
        bytes: Vec<u8>,
    },
    JournalTruncate {
        len: usize,
    },
    WallTime,
    Random {
        len: usize,
    },
    DeviceFacts,
    UsbFacts,
}

impl fmt::Debug for PortCall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PortCall::Connect => f.write_str("Connect"),
            PortCall::Write { bytes } => hidden(f, "Write", bytes),
            PortCall::Read { max } => f.debug_tuple("Read").field(max).finish(),
            PortCall::CloseLink => f.write_str("CloseLink"),
            PortCall::Http { request } => f.debug_tuple("Http").field(request).finish(),
            PortCall::SecretLoad { slot } => f.debug_tuple("SecretLoad").field(slot).finish(),
            PortCall::SecretSave { slot, value } => f
                .debug_tuple("SecretSave")
                .field(slot)
                .field(value)
                .finish(),
            PortCall::SecretDelete { slot } => f.debug_tuple("SecretDelete").field(slot).finish(),
            PortCall::JournalLoad => f.write_str("JournalLoad"),
            PortCall::JournalAppend { bytes } => hidden(f, "JournalAppend", bytes),
            PortCall::JournalReplace { bytes } => hidden(f, "JournalReplace", bytes),
            PortCall::JournalTruncate { len } => {
                f.debug_tuple("JournalTruncate").field(len).finish()
            }
            PortCall::WallTime => f.write_str("WallTime"),
            PortCall::Random { len } => f.debug_tuple("Random").field(len).finish(),
            PortCall::DeviceFacts => f.write_str("DeviceFacts"),
            PortCall::UsbFacts => f.write_str("UsbFacts"),
        }
    }
}

/// What a machine emits: a call and when to give up on it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PortRequest {
    pub call: PortCall,
    pub deadline: Ticks,
}

impl Timed for PortRequest {
    fn deadline(&self) -> Ticks {
        if flawed!(requests_never_expire) {
            return Ticks(u64::MAX);
        }
        self.deadline
    }
}

/// Random bytes on their way back. Hidden from `Debug`: they become keys.
#[derive(Clone, PartialEq, Eq)]
pub struct RandomBytes(pub Vec<u8>);

impl fmt::Debug for RandomBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RandomBytes(***)")
    }
}

/// What came of a [`PortCall`].
#[derive(Clone, PartialEq)]
pub enum PortResult {
    Connected(Result<LinkProperties, ConnectError>),
    Wrote(Result<(), WriteError>),
    /// The bytes read; empty means "nothing yet".
    Read(Result<Vec<u8>, LinkError>),
    LinkClosed(Result<(), LinkError>),
    Http(Result<HttpResponse, HttpError>),
    SecretLoaded(Result<Option<Secret>, SecretError>),
    SecretSaved(Result<(), SecretError>),
    SecretDeleted(Result<(), SecretError>),
    JournalLoaded(Result<Vec<u8>, JournalError>),
    JournalAppended(Result<(), JournalError>),
    JournalReplaced(Result<(), JournalError>),
    JournalTruncated(Result<(), JournalError>),
    WallTime(Option<u64>),
    Random(Result<RandomBytes, EntropyError>),
    DeviceFacts(Result<DeviceFacts, FactsError>),
    UsbFacts(Result<Vec<UsbFacts>, FactsError>),
}

impl fmt::Debug for PortResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use PortResult as R;
        let (name, value): (&str, &dyn fmt::Debug) = match self {
            R::Read(Ok(bytes)) => return hidden(f, "Read", bytes),
            R::JournalLoaded(Ok(bytes)) => return hidden(f, "JournalLoaded", bytes),
            R::Connected(r) => ("Connected", r),
            R::Wrote(r) => ("Wrote", r),
            R::Read(r) => ("Read", r),
            R::LinkClosed(r) => ("LinkClosed", r),
            R::Http(r) => ("Http", r),
            R::SecretLoaded(r) => ("SecretLoaded", r),
            R::SecretSaved(r) => ("SecretSaved", r),
            R::SecretDeleted(r) => ("SecretDeleted", r),
            R::JournalLoaded(r) => ("JournalLoaded", r),
            R::JournalAppended(r) => ("JournalAppended", r),
            R::JournalReplaced(r) => ("JournalReplaced", r),
            R::JournalTruncated(r) => ("JournalTruncated", r),
            R::WallTime(r) => ("WallTime", r),
            R::Random(r) => ("Random", r),
            R::DeviceFacts(r) => ("DeviceFacts", r),
            R::UsbFacts(r) => ("UsbFacts", r),
        };
        f.debug_tuple(name).field(value).finish()
    }
}

/// The port inputs a machine receives. A machine's `Input` type implements
/// `From<PortInput>`, and its [`Machine::lapsed`] says what a call that timed
/// out, was lost or was never made means.
#[derive(Clone, PartialEq, Debug)]
pub enum PortInput {
    Done(EffectId, PortResult),
    Timer,
}

/// The six ports of one host, each injected separately by the program that
/// assembles it, plus the one link currently open.
///
/// The clock and pacer are separate borrows: on a real host one object reads
/// the time and another sleeps.
pub struct Ports<'a, K: Connector> {
    pub connector: &'a mut K,
    pub http: &'a mut dyn HttpTransport,
    pub secrets: &'a mut dyn SecretStore,
    pub journal: &'a mut dyn JournalStore,
    pub clock: &'a dyn Clock,
    pub pacer: &'a mut dyn Pacer,
    pub wall: &'a dyn WallClock,
    pub entropy: &'a mut dyn Entropy,
    pub facts: &'a mut dyn HardwareFacts,
    /// The open link. The driver sets it on `Connect`.
    pub link: Option<K::Link>,
}

impl<K: Connector> Ports<'_, K>
where
    K::Link: ByteLink,
{
    /// Makes the one trait call that `request` stands for.
    pub fn perform(&mut self, request: PortRequest) -> PortResult {
        let wait = Wait::Until(request.deadline);
        match request.call {
            PortCall::Connect => {
                if let Some(mut old) = self.link.take() {
                    // The old link is being thrown away either way.
                    let _ = old.close();
                }
                PortResult::Connected(self.connector.connect(wait).map(|link| {
                    let properties = link.properties();
                    self.link = Some(link);
                    properties
                }))
            }
            PortCall::Write { bytes } => PortResult::Wrote(match self.link.as_mut() {
                Some(link) => link.write(&bytes, wait),
                None => Err(WriteError::nothing_sent(LinkError::Closed)),
            }),
            PortCall::Read { max } => PortResult::Read(match self.link.as_mut() {
                Some(link) => {
                    let mut buf = vec![0; max.min(MAX_READ)];
                    link.read(&mut buf, wait).map(|n| {
                        buf.truncate(n);
                        buf
                    })
                }
                None => Err(LinkError::Closed),
            }),
            PortCall::CloseLink => PortResult::LinkClosed(match self.link.take() {
                Some(mut link) => link.close(),
                None => Ok(()),
            }),
            PortCall::Http { request } => PortResult::Http(self.http.send(&request, wait)),
            PortCall::SecretLoad { slot } => PortResult::SecretLoaded(self.secrets.load(slot)),
            PortCall::SecretSave { slot, value } => {
                PortResult::SecretSaved(self.secrets.save(slot, &value))
            }
            PortCall::SecretDelete { slot } => PortResult::SecretDeleted(self.secrets.delete(slot)),
            PortCall::JournalLoad => PortResult::JournalLoaded(self.journal.load()),
            PortCall::JournalAppend { bytes } => {
                PortResult::JournalAppended(self.journal.append(&bytes))
            }
            PortCall::JournalReplace { bytes } => {
                PortResult::JournalReplaced(self.journal.replace(&bytes))
            }
            PortCall::JournalTruncate { len } => {
                PortResult::JournalTruncated(self.journal.truncate(len))
            }
            PortCall::WallTime => PortResult::WallTime(self.wall.unix_seconds()),
            PortCall::Random { len } => {
                PortResult::Random(if len > MAX_RANDOM && !flawed!(random_unbounded) {
                    Err(EntropyError::Unavailable)
                } else {
                    let mut buf = vec![0; len];
                    self.entropy.fill(&mut buf).map(|()| RandomBytes(buf))
                })
            }
            PortCall::DeviceFacts => PortResult::DeviceFacts(self.facts.device()),
            PortCall::UsbFacts => PortResult::UsbFacts(self.facts.usb()),
        }
    }
}

/// [`Ports`] plus somewhere for events to go.
struct PortDriver<'p, 'a, K: Connector, E> {
    ports: &'p mut Ports<'a, K>,
    on_event: &'p mut dyn FnMut(&E),
}

impl<M, K> Driver<M> for PortDriver<'_, '_, K, M::Event>
where
    M: Machine<Effect = PortRequest>,
    M::Input: From<PortInput>,
    K: Connector,
    K::Link: ByteLink,
{
    fn now(&mut self) -> Ticks {
        self.ports.clock.now()
    }
    fn perform(&mut self, id: EffectId, effect: PortRequest) -> M::Input {
        PortInput::Done(id, self.ports.perform(effect)).into()
    }
    fn wait_until(&mut self, at: Ticks) -> M::Input {
        let left = at.saturating_since(self.ports.clock.now());
        if !left.is_zero() {
            self.ports.pacer.pause(left);
        }
        PortInput::Timer.into()
    }
    fn event(&mut self, event: &M::Event) {
        (self.on_event)(event);
    }
}

/// Runs a port machine on the calling thread against real or fake ports. See
/// [`effect_machine::run_blocking`] for the order of work, the budget and what
/// `first` holds afterwards (give it again only if it is still there).
pub fn run_blocking<M, K>(
    machine: &mut M,
    ports: &mut Ports<'_, K>,
    out: &mut Outbox<PortRequest, M::Event>,
    first: &mut Option<M::Input>,
    max_steps: usize,
    on_event: &mut dyn FnMut(&M::Event),
) -> End
where
    M: Machine<Effect = PortRequest>,
    M::Input: From<PortInput>,
    K: Connector,
    K::Link: ByteLink,
{
    let mut driver = PortDriver { ports, on_event };
    effect_machine::run_blocking(machine, &mut driver, out, first, max_steps)
}
