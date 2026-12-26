//! The stage machine.
//!
//! | phase | ends by |
//! |---|---|
//! | scanning | `ScanDone`, or 15 s |
//! | a stage of a join | its event, or its limit of PRV00 8.4 |
//! | restoring | 30 s in all, then retried after 5, 10, 20 ... 300 s |
//! | up | loss |
//!
//! A `Busy` port call is tried again after 100 ms, 3 times in all. Nothing is
//! retried after any other error, and a candidate is never joined twice.

use core::time::Duration;

use mono_clock::{MonoClock, Ticks, Wait};

use crate::port::{AddressEvent, AddressPort, Negotiated, PortError, ProbeResult};
use crate::port::{StationEvent, StationPort};
use crate::{
    Checks, Confidence, Credentials, ErrorCode, JoinError, JoinEvent, JoinFailure, NetworkError,
    NetworkJoin, ScanState, Security, Stage, Warnings,
};

/// PRV00 13: scan entries kept.
const MAX_ENTRIES: u8 = 64;
/// PRV00 8.4.
const SCAN_LIMIT: Duration = Duration::from_secs(15);
const RESTORE_LIMIT: Duration = Duration::from_secs(30);
const FIRST_BACKOFF: Duration = Duration::from_secs(5);
const MAX_BACKOFF: Duration = Duration::from_secs(300);
/// Tries of a call that answers `Busy`, and the pause between them.
const TRIES: u8 = 3;
const PAUSE: Duration = Duration::from_millis(100);
/// Events read from one port in one call, so a flood cannot hold the caller.
const DRAIN: usize = 64;
/// Events waiting to be read, and the room one request may need.
const QUEUE: usize = 8;
const ROOM: usize = 4;

/// A call to a lower port that has not been accepted yet.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Call {
    Scan,
    Join,
    Probe(Stage),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Trial,
    Restore,
}

#[derive(Clone, Copy)]
struct Attempt {
    kind: Kind,
    stage: Stage,
    checks: Checks,
    /// The end of this stage.
    stage_end: Ticks,
    /// The end of a whole restore.
    end: Ticks,
    minimum: Security,
    negotiated: Security,
    warnings: Warnings,
}

#[derive(Clone, Copy)]
enum Phase {
    Idle,
    Scanning { end: Ticks, entries: u8 },
    Joining(Attempt),
    Up(Attempt),
    Waiting { until: Ticks },
}

/// The [`NetworkJoin`] built from a radio, an IP stack and a clock.
pub struct Joiner<S, A, C> {
    station: S,
    address: A,
    clock: C,
    phase: Phase,
    pending: Option<(Call, u8, Ticks)>,
    /// What `Join` sends: a candidate until accepted, or the committed network
    /// for as long as it is being restored or held.
    credentials: Option<Credentials>,
    backoff: Duration,
    events: [Option<JoinEvent>; QUEUE],
    queued: usize,
    dead: bool,
}

impl<S: StationPort, A: AddressPort, C: MonoClock> Joiner<S, A, C> {
    /// An idle joiner. It owns its ports.
    pub fn new(station: S, address: A, clock: C) -> Self {
        Self {
            station,
            address,
            clock,
            phase: Phase::Idle,
            pending: None,
            credentials: None,
            backoff: FIRST_BACKOFF,
            events: [None; QUEUE],
            queued: 0,
            dead: false,
        }
    }

    /// The radio, for its owner.
    pub fn station(&mut self) -> &mut S {
        &mut self.station
    }

    /// The IP stack, for its owner.
    pub fn address(&mut self) -> &mut A {
        &mut self.address
    }

    /// Give a new radio handle after `RadioFault`. The old one is returned.
    pub fn replace_station(&mut self, station: S) -> S {
        self.dead = false;
        self.phase = Phase::Idle;
        self.pending = None;
        core::mem::replace(&mut self.station, station)
    }

    fn push(&mut self, event: JoinEvent) {
        if let Some(slot) = self.events.get_mut(self.queued) {
            *slot = Some(event);
            self.queued += 1;
        }
    }

    fn pop(&mut self) -> Option<JoinEvent> {
        let first = self.events[0].take()?;
        self.events.rotate_left(1);
        self.queued -= 1;
        Some(first)
    }

    fn accepting(&self) -> Result<(), JoinError> {
        match (self.dead, self.queued + ROOM <= QUEUE) {
            (true, _) => Err(JoinError::RadioFault),
            (false, false) => Err(JoinError::Busy),
            (false, true) => Ok(()),
        }
    }

    fn after(&self, wait: Duration) -> Ticks {
        self.clock.now().saturating_add(wait)
    }

    /// Drop the link and any address. A radio that cannot is dead.
    fn disconnect(&mut self) {
        // The address goes with the link even if the stack objects.
        let _ = self.address.release();
        if self.station.leave().is_err() {
            self.dead = true;
        }
        self.pending = None;
    }

    /// End whatever is in progress, telling the caller how it ended.
    fn abandon(&mut self) {
        match self.phase {
            Phase::Scanning { .. } => self.push(JoinEvent::ScanDone(ScanState::Failed)),
            Phase::Joining(attempt) if !flawed!(silent_cancel) => {
                let cancelled = failure(attempt, ErrorCode::Cancelled);
                self.push(match attempt.kind {
                    Kind::Trial => JoinEvent::Failed(cancelled),
                    Kind::Restore => restore_failed(cancelled),
                });
            }
            _ => {}
        }
        self.phase = Phase::Idle;
        self.credentials = None;
        self.disconnect();
    }

    fn attempt(&mut self, kind: Kind, checks: Checks, minimum: Security) {
        let attempt = Attempt {
            kind,
            stage: Stage::Associate,
            checks,
            stage_end: self.after(Duration::from_secs(Stage::Associate.limit_seconds())),
            end: self.after(RESTORE_LIMIT),
            minimum,
            negotiated: Security::Open,
            warnings: Warnings::NONE,
        };
        self.phase = Phase::Joining(attempt);
        if kind == Kind::Trial {
            self.push(JoinEvent::Stage(Stage::Associate));
        }
        self.call(Call::Join, 1);
    }

    /// Make a call; on `Busy`, leave it to be made again.
    fn call(&mut self, call: Call, tries: u8) {
        let result = match call {
            Call::Scan => self.station.scan(),
            Call::Join => match &self.credentials {
                Some(credentials) => self.station.join(credentials),
                None => Err(PortError::Failed),
            },
            Call::Probe(stage) => self.address.start(stage),
        };
        self.pending = None;
        let error = match result {
            Ok(()) => {
                let trial = matches!(self.phase, Phase::Joining(a) if a.kind == Kind::Trial);
                if call == Call::Join && trial {
                    // A candidate is sent once and then forgotten.
                    self.credentials = None;
                }
                return;
            }
            Err(error) => error,
        };
        let again = tries < TRIES || flawed!(unbounded_retry);
        if error == PortError::Busy && again {
            self.pending = Some((call, tries.saturating_add(1), self.after(PAUSE)));
            return;
        }
        if error == PortError::Disconnected {
            self.dead = true;
        }
        let code = match call {
            Call::Probe(_) => ErrorCode::Internal,
            Call::Scan | Call::Join => ErrorCode::RadioFault,
        };
        self.end(code, Confidence::Reported);
    }

    /// The present scan or attempt is over, for this reason.
    fn end(&mut self, error: ErrorCode, confidence: Confidence) {
        match self.phase {
            Phase::Scanning { .. } => {
                self.disconnect();
                self.scanned(ScanState::Failed);
            }
            Phase::Joining(attempt) => {
                self.disconnect();
                let ended = JoinFailure {
                    confidence,
                    ..failure(attempt, error)
                };
                match attempt.kind {
                    Kind::Trial => {
                        self.phase = Phase::Idle;
                        self.credentials = None;
                        self.push(JoinEvent::Failed(ended));
                    }
                    Kind::Restore => {
                        self.retry_later();
                        self.push(restore_failed(ended));
                    }
                }
            }
            Phase::Up(attempt) => {
                self.disconnect();
                match attempt.kind {
                    Kind::Trial => self.phase = Phase::Idle,
                    Kind::Restore => self.retry_later(),
                }
                self.push(JoinEvent::Lost(JoinFailure {
                    confidence,
                    ..failure(attempt, error)
                }));
            }
            Phase::Idle | Phase::Waiting { .. } => {}
        }
    }

    /// Report the scan and go back to waiting for a restore, if one is owed.
    fn scanned(&mut self, state: ScanState) {
        self.phase = match self.credentials {
            Some(_) => Phase::Waiting {
                until: self.after(self.backoff),
            },
            None => Phase::Idle,
        };
        self.push(JoinEvent::ScanDone(state));
    }

    fn retry_later(&mut self) {
        self.phase = match flawed!(no_restore_retry) {
            true => Phase::Idle,
            false => Phase::Waiting {
                until: self.after(self.backoff),
            },
        };
        let doubled = self.backoff.saturating_mul(2);
        self.backoff = match flawed!(backoff_unbounded) {
            true => doubled,
            false => doubled.min(MAX_BACKOFF),
        };
    }

    /// Move to the next stage, or finish.
    fn advance(&mut self, mut attempt: Attempt) {
        let next = match attempt.stage {
            Stage::Associate => Stage::KeyHandshake,
            Stage::KeyHandshake => Stage::Address,
            Stage::Address if flawed!(skips_gateway) => Stage::Dns,
            Stage::Address => Stage::Gateway,
            Stage::Gateway => Stage::Dns,
            Stage::Dns => Stage::Reachability,
            Stage::Reachability => return self.finish(attempt),
        };
        // A restore needs only the link and an address.
        if attempt.kind == Kind::Restore && next > Stage::Address {
            return self.finish(attempt);
        }
        attempt.stage = next;
        attempt.stage_end = self.after(Duration::from_secs(next.limit_seconds()));
        self.phase = Phase::Joining(attempt);
        if attempt.kind == Kind::Trial {
            self.push(JoinEvent::Stage(next));
        }
        if next >= Stage::Address {
            self.call(Call::Probe(next), 1);
        }
    }

    fn finish(&mut self, attempt: Attempt) {
        self.phase = Phase::Up(attempt);
        match attempt.kind {
            Kind::Trial => self.push(JoinEvent::Joined {
                security: attempt.negotiated,
                warnings: attempt.warnings,
            }),
            Kind::Restore => {
                self.backoff = FIRST_BACKOFF;
                self.push(JoinEvent::Restored);
            }
        }
    }

    /// A check did not pass: fatal if required, a warning if not.
    fn check_failed(&mut self, mut attempt: Attempt, error: NetworkError, warning: Warnings) {
        attempt.warnings = attempt.warnings.with(warning);
        self.phase = Phase::Joining(attempt);
        if attempt.checks.requires(attempt.stage) && !flawed!(ignores_required) {
            self.end(ErrorCode::Network(error), Confidence::Reported);
        } else {
            self.advance(attempt);
        }
    }

    fn joined(&mut self, mut attempt: Attempt, negotiated: Negotiated, weak_signal: bool) {
        // The floor: known, at least what was asked, and WPA3 only with
        // protected management frames. Otherwise no frame is ever sent.
        let security = match negotiated {
            Negotiated::Known {
                security,
                protected_management,
            } => {
                let strong = security >= attempt.minimum || flawed!(accepts_weaker);
                let protected = security != Security::Wpa3Personal
                    || protected_management
                    || flawed!(accepts_unprotected);
                (strong && protected).then_some(security)
            }
            Negotiated::Unknown => flawed!(accepts_unknown).then_some(attempt.minimum),
        };
        let Some(security) = security else {
            let error = ErrorCode::Network(NetworkError::SecurityModeUnsupported);
            return self.end(error, Confidence::Reported);
        };
        attempt.negotiated = security;
        if weak_signal {
            attempt.warnings = attempt.warnings.with(Warnings::WEAK_SIGNAL);
        }
        if attempt.stage == Stage::Associate {
            // The driver did not report association: the handshake is done too.
            attempt.stage = Stage::KeyHandshake;
            if attempt.kind == Kind::Trial {
                self.push(JoinEvent::Stage(Stage::KeyHandshake));
            }
        }
        self.advance(attempt);
    }

    /// Returns an event to hand straight to the caller, if the radio's event
    /// is one.
    fn on_station(&mut self, event: StationEvent) -> Option<JoinEvent> {
        // Events of a request that has not been accepted belong to no one.
        if matches!(self.pending, Some((Call::Scan | Call::Join, ..))) {
            return None;
        }
        match (self.phase, event) {
            (Phase::Scanning { end, entries }, StationEvent::ScanEntry(entry)) => {
                if entries >= MAX_ENTRIES && !flawed!(unbounded_scan) {
                    return None;
                }
                self.phase = Phase::Scanning {
                    end,
                    entries: entries.saturating_add(1),
                };
                return Some(JoinEvent::ScanEntry(entry));
            }
            (Phase::Scanning { .. }, StationEvent::ScanDone(ok)) => {
                let state = if ok {
                    ScanState::Done
                } else {
                    ScanState::Failed
                };
                self.scanned(state);
            }
            (Phase::Joining(attempt), StationEvent::Associated)
                if attempt.stage == Stage::Associate =>
            {
                self.advance(attempt);
            }
            (
                Phase::Joining(attempt),
                StationEvent::Joined {
                    negotiated,
                    weak_signal,
                },
            ) if attempt.stage <= Stage::KeyHandshake => {
                self.joined(attempt, negotiated, weak_signal);
            }
            (Phase::Joining(attempt), StationEvent::JoinFailed { reason, confidence })
                if attempt.stage <= Stage::KeyHandshake =>
            {
                self.end(ErrorCode::Network(reason), confidence);
            }
            (Phase::Joining(_) | Phase::Up(_), StationEvent::Left) => {
                if !flawed!(ignores_loss) {
                    let error = ErrorCode::Network(NetworkError::LinkLost);
                    self.end(error, Confidence::Reported);
                }
            }
            (Phase::Up(attempt), StationEvent::Joined { .. }) if flawed!(second_result) => {
                self.finish(attempt);
            }
            // Anything out of turn is ignored.
            _ => {}
        }
        None
    }

    fn on_address(&mut self, event: AddressEvent) {
        let unsent = matches!(self.pending, Some((Call::Probe(_), ..)));
        match (self.phase, event) {
            (Phase::Joining(attempt), AddressEvent::Done(stage, result))
                if stage == attempt.stage && stage >= Stage::Address && !unsent =>
            {
                self.probed(attempt, result);
            }
            (
                Phase::Joining(mut attempt) | Phase::Up(mut attempt),
                AddressEvent::Regressed(stage),
            ) => {
                if stage < Stage::Address || stage > attempt.stage {
                    return;
                }
                if attempt.checks.requires(stage) {
                    attempt.stage = stage;
                    self.phase = match self.phase {
                        Phase::Up(_) => Phase::Up(attempt),
                        _ => Phase::Joining(attempt),
                    };
                    self.end(ErrorCode::Network(cause(stage)), Confidence::Reported);
                }
            }
            _ => {}
        }
    }

    fn probed(&mut self, attempt: Attempt, result: ProbeResult) {
        let error = match (attempt.stage, result) {
            (_, ProbeResult::Passed) => return self.advance(attempt),
            (Stage::Address, ProbeResult::Refused) => NetworkError::AddressRefused,
            (Stage::Address, ProbeResult::Conflict) => NetworkError::AddressConflict,
            (stage, _) => cause(stage),
        };
        let warning = match (attempt.stage, result) {
            (Stage::Address, _) => Warnings::NONE,
            (_, ProbeResult::Captive) => Warnings::CAPTIVE_PORTAL_SUSPECTED,
            _ => Warnings::NO_INTERNET,
        };
        self.check_failed(attempt, error, warning);
    }

    /// Deadlines, retries and the next restore.
    fn on_time(&mut self) {
        let now = self.clock.now();
        match self.phase {
            Phase::Scanning { end, .. } if now >= end => {
                return self.end(ErrorCode::RadioFault, Confidence::Reported);
            }
            Phase::Joining(attempt) if !flawed!(no_deadline) => {
                let restore_over = attempt.kind == Kind::Restore && now >= attempt.end;
                if now >= attempt.stage_end || restore_over {
                    return self.expired(attempt);
                }
            }
            Phase::Waiting { until } if now >= until => {
                if let Some(minimum) = self.credentials.as_ref().map(Credentials::security) {
                    self.attempt(Kind::Restore, Checks::NONE, minimum);
                }
                return;
            }
            _ => {}
        }
        match self.pending {
            Some((call, tries, at)) if now >= at => self.call(call, tries),
            _ => {}
        }
    }

    fn expired(&mut self, attempt: Attempt) {
        match attempt.stage {
            Stage::Associate | Stage::KeyHandshake => {
                self.end(ErrorCode::Timeout(attempt.stage), Confidence::Reported);
            }
            Stage::Address => {
                let error = ErrorCode::Network(NetworkError::AddressTimeout);
                self.end(error, Confidence::Reported);
            }
            stage => {
                // A probe never accepted must not be sent again later.
                self.pending = None;
                self.check_failed(attempt, cause(stage), Warnings::NO_INTERNET);
            }
        }
    }

    /// `wait`, but no later than the next thing this joiner must do.
    fn capped(&self, wait: Wait) -> Wait {
        let due = match self.phase {
            Phase::Scanning { end, .. } => Some(end),
            Phase::Joining(attempt) => Some(attempt.stage_end.min(attempt.end)),
            Phase::Waiting { until } => Some(until),
            Phase::Idle | Phase::Up(_) => None,
        };
        let due = match (due, self.pending) {
            (Some(due), Some((_, _, retry))) => Some(due.min(retry)),
            (due, _) => due,
        };
        match (wait, due) {
            (Wait::Until(asked), Some(due)) => Wait::Until(asked.min(due)),
            (wait, _) => wait,
        }
    }

    fn poll(&mut self, wait: Wait) -> Option<JoinEvent> {
        let wait = self.capped(wait);
        for _ in 0..DRAIN {
            if self.queued > 0 || self.dead {
                break;
            }
            match self.station.next_event(wait) {
                Ok(Some(event)) => {
                    if let Some(out) = self.on_station(event) {
                        return Some(out);
                    }
                }
                Ok(None) => break,
                Err(error) => {
                    self.dead = error == PortError::Disconnected;
                    self.end(ErrorCode::RadioFault, Confidence::Reported);
                    break;
                }
            }
        }
        for _ in 0..DRAIN {
            if self.queued > 0 || self.dead {
                break;
            }
            match self.address.next_event(wait) {
                Ok(Some(event)) => self.on_address(event),
                Ok(None) => break,
                Err(_) => {
                    self.end(ErrorCode::Internal, Confidence::Reported);
                    break;
                }
            }
        }
        if self.queued == 0 {
            self.on_time();
        }
        None
    }
}

fn restore_failed(ended: JoinFailure) -> JoinEvent {
    let warnings = ended.warnings.with(Warnings::RESTORE_FAILED);
    JoinEvent::RestoreFailed(JoinFailure { warnings, ..ended })
}

/// The network error that names a failed stage from `Address` on.
fn cause(stage: Stage) -> NetworkError {
    match stage {
        Stage::Gateway => NetworkError::NoGateway,
        Stage::Dns => NetworkError::DnsFailed,
        Stage::Reachability => NetworkError::Unreachable,
        _ => NetworkError::AddressTimeout,
    }
}

fn failure(attempt: Attempt, error: ErrorCode) -> JoinFailure {
    JoinFailure {
        error,
        stage: attempt.stage,
        confidence: Confidence::Reported,
        warnings: attempt.warnings,
    }
}

impl<S: StationPort, A: AddressPort, C: MonoClock> NetworkJoin for Joiner<S, A, C> {
    fn start_scan(&mut self) -> Result<(), JoinError> {
        self.accepting()?;
        // PRV00 8.2 scans only when nothing else is going on.
        if !matches!(self.phase, Phase::Idle | Phase::Waiting { .. }) {
            return Err(JoinError::Busy);
        }
        self.phase = Phase::Scanning {
            end: self.after(SCAN_LIMIT),
            entries: 0,
        };
        self.call(Call::Scan, 1);
        Ok(())
    }

    fn begin(&mut self, candidate: &Credentials, checks: Checks) -> Result<(), JoinError> {
        self.accepting()?;
        if matches!(self.phase, Phase::Joining(a) if a.kind == Kind::Trial) {
            return Err(JoinError::Busy);
        }
        self.abandon();
        self.backoff = FIRST_BACKOFF;
        self.credentials = Some(candidate.clone());
        self.attempt(Kind::Trial, checks, candidate.security());
        Ok(())
    }

    fn restore(&mut self, committed: Option<&Credentials>) -> Result<(), JoinError> {
        self.accepting()?;
        self.abandon();
        self.backoff = FIRST_BACKOFF;
        match committed {
            Some(committed) => {
                self.credentials = Some(committed.clone());
                self.attempt(Kind::Restore, Checks::NONE, committed.security());
            }
            None => self.push(JoinEvent::Restored),
        }
        Ok(())
    }

    fn leave(&mut self) -> Result<(), JoinError> {
        self.accepting()?;
        self.abandon();
        Ok(())
    }

    fn next_event(&mut self, wait: Wait) -> Result<Option<JoinEvent>, JoinError> {
        if let Some(event) = self.pop() {
            return Ok(Some(event));
        }
        if self.dead {
            return Err(JoinError::RadioFault);
        }
        if let Some(event) = self.poll(wait) {
            return Ok(Some(event));
        }
        Ok(self.pop())
    }
}
