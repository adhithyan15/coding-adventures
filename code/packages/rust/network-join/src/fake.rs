//! Scripted ports: a few access points and an IP stack, with faults to switch
//! on and off. No radio, no sockets; time is the injected clock's.

use core::time::Duration;

use mono_clock::{MonoClock, Ticks, Wait};

use crate::port::{AddressEvent, AddressPort, Negotiated, PortError, ProbeResult};
use crate::port::{StationEvent, StationPort};
use crate::{
    Confidence, Credentials, NetworkError, ScanEntry, ScanSecurity, Security, Ssid, Stage,
};

/// Access points one station can see.
const ACCESS_POINTS: usize = 80;
/// Events on the way.
const PENDING: usize = 96;

/// Events due at a time, delivered in the order asked for.
#[derive(Clone, Copy)]
struct Pending<E> {
    events: [Option<(Ticks, E)>; PENDING],
    len: usize,
}

impl<E: Copy> Pending<E> {
    fn new() -> Self {
        Self {
            events: [None; PENDING],
            len: 0,
        }
    }

    fn push(&mut self, at: Ticks, event: E) {
        if let Some(slot) = self.events.get_mut(self.len) {
            *slot = Some((at, event));
            self.len += 1;
        }
    }

    fn take(&mut self, now: Ticks) -> Option<E> {
        let (at, event) = self.events[0]?;
        if at > now {
            return None;
        }
        self.events.rotate_left(1);
        self.events[PENDING - 1] = None;
        self.len -= 1;
        Some(event)
    }

    fn clear(&mut self) {
        *self = Self::new();
    }
}

/// An access point and how it misbehaves. Set the fields to inject a fault and
/// put them back to end it.
#[derive(Clone, Copy)]
pub struct Access {
    /// Its name.
    pub ssid: Ssid,
    /// What it offers.
    pub security: Security,
    passphrase: [u8; 64],
    passphrase_len: usize,
    /// Signal in dBm. Below -80 is weak, below -90 cannot be joined.
    pub signal: i8,
    /// Present at all.
    pub up: bool,
    /// Answer no name in the key handshake: the client times out.
    pub silent_handshake: bool,
    /// Never answer the association.
    pub silent: bool,
    /// Refuse with this reason.
    pub refuses: Option<NetworkError>,
    /// Whether management frames are protected.
    pub protects_management: bool,
    /// Whether the driver cannot tell what was negotiated.
    pub hides_security: bool,
}

impl Access {
    /// A healthy access point. A passphrase over 64 bytes is cut.
    pub fn new(ssid: &[u8], security: Security, passphrase: &[u8]) -> Self {
        let len = passphrase.len().min(64);
        let mut kept = [0; 64];
        kept[..len].copy_from_slice(&passphrase[..len]);
        Self {
            ssid: Ssid::new(ssid).unwrap_or_else(|| Ssid::new(b"").expect("empty fits")),
            security,
            passphrase: kept,
            passphrase_len: len,
            signal: -50,
            up: true,
            silent_handshake: false,
            silent: false,
            refuses: None,
            protects_management: true,
            hides_security: false,
        }
    }
}

/// A scripted radio.
pub struct FakeStation<C> {
    clock: C,
    access: [Option<Access>; ACCESS_POINTS],
    pending: Pending<StationEvent>,
    joined: Option<usize>,
    /// Added before every event: a slow network.
    pub delay: Duration,
    /// Calls still to answer `Busy`.
    pub busy: u32,
    /// The radio was reset: every call fails.
    pub reset: bool,
    /// Calls fail without ending the epoch.
    pub broken: bool,
    /// `leave` fails and the radio stays where it was.
    pub leave_fails: bool,
    /// Whether association is reported apart from the join.
    pub reports_association: bool,
    /// Scans never finish.
    pub scan_hangs: bool,
    /// Joins accepted so far.
    pub joins: u32,
}

impl<C: MonoClock> FakeStation<C> {
    /// A radio that sees nothing.
    pub fn new(clock: C) -> Self {
        Self {
            clock,
            access: [None; ACCESS_POINTS],
            pending: Pending::new(),
            joined: None,
            delay: Duration::from_millis(10),
            busy: 0,
            reset: false,
            broken: false,
            leave_fails: false,
            reports_association: true,
            scan_hangs: false,
            joins: 0,
        }
    }

    /// Put an access point in range. Its index, or `None` if there is no room.
    pub fn add(&mut self, access: Access) -> Option<usize> {
        let at = self.access.iter().position(Option::is_none)?;
        self.access[at] = Some(access);
        Some(at)
    }

    /// The access point at `index`, to change it.
    pub fn access(&mut self, index: usize) -> Option<&mut Access> {
        self.access.get_mut(index)?.as_mut()
    }

    /// Tell the client the link is gone: a deauthentication, a channel move or
    /// a reboot of the access point. True if it was joined or joining.
    pub fn drop_link(&mut self) -> bool {
        let had = self.joined.take().is_some();
        if had {
            // What was still on its way is lost with the link.
            self.pending.clear();
            self.pending.push(self.clock.now(), StationEvent::Left);
        }
        had
    }

    /// Deliver an event as a driver might: at once, asked for or not.
    pub fn inject(&mut self, event: StationEvent) {
        self.pending.push(self.clock.now(), event);
    }

    fn accept(&mut self) -> Result<Ticks, PortError> {
        if self.reset {
            return Err(PortError::Disconnected);
        }
        if self.broken {
            return Err(PortError::Failed);
        }
        if self.busy > 0 {
            self.busy -= 1;
            return Err(PortError::Busy);
        }
        Ok(self.clock.now().saturating_add(self.delay))
    }
}

impl<C: MonoClock> StationPort for FakeStation<C> {
    fn scan(&mut self) -> Result<(), PortError> {
        let at = self.accept()?;
        for access in self.access.iter().flatten().filter(|a| a.up) {
            let security = match access.security {
                Security::Open => ScanSecurity::Open,
                Security::Wpa2Personal => ScanSecurity::Wpa2Personal,
                Security::Wpa3Personal => ScanSecurity::Wpa3Personal,
            };
            let entry = ScanEntry {
                ssid: access.ssid,
                security,
                signal: access.signal,
            };
            self.pending.push(at, StationEvent::ScanEntry(entry));
        }
        if !self.scan_hangs {
            self.pending.push(at, StationEvent::ScanDone(true));
        }
        Ok(())
    }

    fn join(&mut self, candidate: &Credentials) -> Result<(), PortError> {
        let at = self.accept()?;
        self.joins += 1;
        let fail = |reason, confidence| StationEvent::JoinFailed { reason, confidence };
        let found = self
            .access
            .iter()
            .position(|a| a.is_some_and(|a| a.up && a.ssid == *candidate.ssid()));
        let Some((index, access)) = found.and_then(|i| Some((i, self.access[i]?))) else {
            let event = fail(NetworkError::NetworkNotFound, Confidence::Reported);
            self.pending.push(at, event);
            return Ok(());
        };
        if access.silent {
            return Ok(());
        }
        let refusal = match access.refuses {
            None if access.signal < -90 => Some(NetworkError::WeakSignal),
            refusal => refusal,
        };
        if let Some(reason) = refusal {
            self.pending.push(at, fail(reason, Confidence::Reported));
            return Ok(());
        }
        if self.reports_association {
            self.pending.push(at, StationEvent::Associated);
        }
        if access.silent_handshake {
            return Ok(());
        }
        let secret = &access.passphrase[..access.passphrase_len];
        if access.security != Security::Open && secret != candidate.passphrase() {
            let event = fail(NetworkError::WrongCredentials, Confidence::Inferred);
            self.pending.push(at, event);
            return Ok(());
        }
        let negotiated = match access.hides_security {
            true => Negotiated::Unknown,
            false => Negotiated::Known {
                security: access.security,
                protected_management: access.protects_management,
            },
        };
        self.joined = Some(index);
        let weak_signal = access.signal < -80;
        self.pending.push(
            at,
            StationEvent::Joined {
                negotiated,
                weak_signal,
            },
        );
        Ok(())
    }

    fn leave(&mut self) -> Result<(), PortError> {
        if self.reset {
            return Err(PortError::Disconnected);
        }
        if self.leave_fails {
            return Err(PortError::Failed);
        }
        self.joined = None;
        self.pending.clear();
        Ok(())
    }

    fn next_event(&mut self, _wait: Wait) -> Result<Option<StationEvent>, PortError> {
        if self.reset {
            return Err(PortError::Disconnected);
        }
        Ok(self.pending.take(self.clock.now()))
    }
}

/// What the IP stack does with one stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// Ends this way.
    With(ProbeResult),
    /// Never answers: no lease, no reply.
    Silence,
}

/// A scripted IP stack.
pub struct FakeAddress<C> {
    clock: C,
    answers: [Answer; 6],
    pending: Pending<AddressEvent>,
    /// Added before every event.
    pub delay: Duration,
    /// Calls still to answer `Busy`.
    pub busy: u32,
    /// Starting and reading fail.
    pub broken: bool,
    /// Reads still to fail, once each.
    pub read_errors: u32,
    /// `release` fails and the address stays.
    pub release_fails: bool,
    /// Steps started so far, by stage.
    pub started: [u32; 6],
}

impl<C: MonoClock> FakeAddress<C> {
    /// A stack on a healthy network.
    pub fn new(clock: C) -> Self {
        Self {
            clock,
            answers: [Answer::With(ProbeResult::Passed); 6],
            pending: Pending::new(),
            delay: Duration::from_millis(10),
            busy: 0,
            broken: false,
            read_errors: 0,
            release_fails: false,
            started: [0; 6],
        }
    }

    fn slot(stage: Stage) -> usize {
        stage as usize - 1
    }

    /// How `stage` ends from now on.
    pub fn answer(&mut self, stage: Stage, answer: Answer) {
        self.answers[Self::slot(stage)] = answer;
    }

    /// A step that had passed stops passing.
    pub fn regress(&mut self, stage: Stage) {
        self.inject(AddressEvent::Regressed(stage));
    }

    /// Deliver an event, asked for or not.
    pub fn inject(&mut self, event: AddressEvent) {
        self.pending.push(self.clock.now(), event);
    }
}

impl<C: MonoClock> AddressPort for FakeAddress<C> {
    fn start(&mut self, stage: Stage) -> Result<(), PortError> {
        if self.broken {
            return Err(PortError::Failed);
        }
        if self.busy > 0 {
            self.busy -= 1;
            return Err(PortError::Busy);
        }
        self.started[Self::slot(stage)] += 1;
        if let Answer::With(result) = self.answers[Self::slot(stage)] {
            let at = self.clock.now().saturating_add(self.delay);
            self.pending.push(at, AddressEvent::Done(stage, result));
        }
        Ok(())
    }

    fn release(&mut self) -> Result<(), PortError> {
        if self.release_fails {
            return Err(PortError::Failed);
        }
        self.pending.clear();
        Ok(())
    }

    fn next_event(&mut self, _wait: Wait) -> Result<Option<AddressEvent>, PortError> {
        if self.broken {
            return Err(PortError::Failed);
        }
        if self.read_errors > 0 {
            self.read_errors -= 1;
            return Err(PortError::Failed);
        }
        Ok(self.pending.take(self.clock.now()))
    }
}
