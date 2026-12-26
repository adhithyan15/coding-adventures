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
/// The most a whole candidate join may take: the sum of its stage limits and a
/// little for polling. It holds even when a late check is not required.
const TRIAL_LIMIT: Duration = Duration::from_secs(75);
/// The longest one port may block while the other may have something to say.
const SLICE: Duration = Duration::from_millis(100);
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
    /// The end of the whole join, restore or recheck.
    end: Ticks,
    /// Testing a joined network again.
    recheck: bool,
    minimum: Security,
    negotiated: Security,
    warnings: Warnings,
}

#[derive(Clone, Copy)]
enum Phase {
    Idle,
    Scanning {
        end: Ticks,
        entries: u8,
        /// When the restore that was waiting is due.
        resume: Option<Ticks>,
    },
    Joining(Attempt),
    Up(Attempt),
    Waiting {
        until: Ticks,
    },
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
    /// The last release failed: an old address may still be configured.
    unreleased: bool,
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
            unreleased: false,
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

    /// Give a new radio handle, after `RadioFault` or at any time. The old one
    /// is returned. Whatever was in progress on it ends and says so; a restore
    /// is retried on the new one.
    pub fn replace_station(&mut self, station: S) -> S {
        if flawed!(forgets_trial_on_replace) {
            self.phase = Phase::Idle;
        }
        self.end(ErrorCode::RadioFault, Confidence::Reported);
        self.dead = false;
        self.pending = None;
        core::mem::replace(&mut self.station, station)
    }

    fn push(&mut self, event: JoinEvent) {
        // `accepting` keeps room for all one request can say.
        self.events
            .iter_mut()
            .skip(self.queued)
            .take(1)
            .for_each(|slot| *slot = Some(event));
        self.queued = (self.queued + 1).min(QUEUE);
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
        // The link goes even if the stack objects to giving up its address.
        self.unreleased = self.address.release().is_err();
        if self.station.leave().is_err() {
            self.dead = true;
        }
        self.pending = None;
    }

    /// Nothing new begins while the old address may still be there.
    fn released(&mut self) -> Result<(), JoinError> {
        if self.unreleased {
            self.unreleased = self.address.release().is_err();
        }
        match self.unreleased && !flawed!(ignores_release_failure) {
            true => Err(JoinError::Internal),
            false => Ok(()),
        }
    }

    /// Make way for a new request, or refuse it and change nothing.
    ///
    /// The old address and link must really be gone first. The address goes
    /// first, so that a stack that keeps it costs nothing. If the radio then
    /// will not leave, what was in progress goes on, unless it cannot: the
    /// radio has ended, or the address it needs has just been given up. Then
    /// it ends as a radio fault, and a committed restore is kept and retried.
    fn clear(&mut self) -> Result<(), JoinError> {
        if flawed!(abandons_before_refusing) {
            self.abandon();
        }
        match self.address.release() {
            Ok(()) => self.unreleased = false,
            Err(_) if flawed!(ignores_release_failure) => {}
            Err(_) => return Err(JoinError::Internal),
        }
        if let Err(error) = self.station.leave() {
            if !flawed!(ignores_failed_leave) {
                self.refused_leave(error);
                return Err(JoinError::RadioFault);
            }
        }
        self.abandon();
        Ok(())
    }

    fn refused_leave(&mut self, error: PortError) {
        let had_address = match self.phase {
            Phase::Up(_) => true,
            Phase::Joining(attempt) => attempt.stage >= Stage::Address,
            Phase::Idle | Phase::Scanning { .. } | Phase::Waiting { .. } => false,
        };
        self.dead = error == PortError::Disconnected;
        if self.dead || had_address {
            self.end(ErrorCode::RadioFault, Confidence::Reported);
        }
    }

    /// Report what an accepted request replaces, and forget it. The link and
    /// address are already gone.
    fn abandon(&mut self) {
        match self.phase {
            Phase::Scanning { .. } => self.push(JoinEvent::ScanDone(ScanState::Failed)),
            Phase::Joining(attempt) if !flawed!(silent_cancel) => {
                let cancelled = failure(attempt, ErrorCode::Cancelled);
                self.push(ended_event(attempt, cancelled));
            }
            _ => {}
        }
        self.phase = Phase::Idle;
        self.credentials = None;
        self.pending = None;
    }

    fn attempt(&mut self, kind: Kind, checks: Checks, minimum: Security) {
        let attempt = Attempt {
            kind,
            stage: Stage::Associate,
            checks,
            stage_end: self.after(Duration::from_secs(Stage::Associate.limit_seconds())),
            end: self.after(match kind {
                Kind::Trial => TRIAL_LIMIT,
                Kind::Restore => RESTORE_LIMIT,
            }),
            recheck: false,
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
                    }
                    Kind::Restore => self.retry_later(),
                }
                self.push(ended_event(attempt, ended));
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
        self.phase = match self.phase_resume() {
            Some(until) => Phase::Waiting { until },
            None => Phase::Idle,
        };
        self.push(JoinEvent::ScanDone(state));
    }

    fn phase_resume(&self) -> Option<Ticks> {
        match self.phase {
            Phase::Scanning { resume, .. } if flawed!(scan_restarts_backoff) => {
                resume.map(|_| self.after(self.backoff))
            }
            Phase::Scanning { resume, .. } => resume,
            _ => None,
        }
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
        // A recheck only asks what was required.
        if attempt.recheck && !attempt.checks.requires(next) {
            attempt.stage = next;
            return self.advance(attempt);
        }
        attempt.stage = next;
        attempt.stage_end = self.after(Duration::from_secs(next.limit_seconds()));
        self.phase = Phase::Joining(attempt);
        if attempt.kind == Kind::Trial && !attempt.recheck {
            self.push(JoinEvent::Stage(next));
        }
        if next >= Stage::Address {
            self.call(Call::Probe(next), 1);
        }
    }

    fn finish(&mut self, mut attempt: Attempt) {
        if attempt.recheck {
            attempt.recheck = false;
            self.phase = Phase::Up(attempt);
            return self.push(JoinEvent::Rechecked(Ok(())));
        }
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
            (
                Phase::Scanning {
                    end,
                    entries,
                    resume,
                },
                StationEvent::ScanEntry(entry),
            ) => {
                if entries >= MAX_ENTRIES && !flawed!(unbounded_scan) {
                    return None;
                }
                self.phase = Phase::Scanning {
                    end,
                    entries: entries.saturating_add(1),
                    resume,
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
                let reached = stage <= attempt.stage || attempt.recheck;
                if stage < Stage::Address || !reached {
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
        if self.overdue() {
            return self.expire();
        }
        let now = self.clock.now();
        match self.phase {
            Phase::Waiting { until } if now >= until => return self.restore_again(),
            _ => {}
        }
        match self.pending {
            Some((call, tries, at)) if now >= at => self.call(call, tries),
            _ => {}
        }
    }

    /// Whether a deadline has passed.
    fn overdue(&self) -> bool {
        let now = self.clock.now();
        match self.phase {
            Phase::Scanning { end, .. } => now >= end,
            Phase::Joining(a) if !flawed!(no_deadline) => now >= a.stage_end.min(a.end),
            _ => false,
        }
    }

    fn expire(&mut self) {
        match self.phase {
            Phase::Scanning { .. } => self.end(ErrorCode::RadioFault, Confidence::Reported),
            Phase::Joining(attempt) if self.clock.now() >= attempt.end => {
                // Too late for any of it, required or not.
                self.end(ErrorCode::Timeout(attempt.stage), Confidence::Reported);
            }
            Phase::Joining(attempt) => self.expired(attempt),
            _ => {}
        }
    }

    fn restore_again(&mut self) {
        // Waiting implies credentials; without them the join below fails.
        let minimum = self
            .credentials
            .as_ref()
            .map_or(Security::Wpa3Personal, Credentials::security);
        if self.released().is_err() {
            self.retry_later();
            let ended = JoinFailure {
                error: ErrorCode::Internal,
                stage: Stage::Address,
                confidence: Confidence::Reported,
                warnings: Warnings::NONE,
            };
            return self.push(restore_failed(ended));
        }
        self.attempt(Kind::Restore, Checks::NONE, minimum);
    }

    /// The stage of the join in progress ran out of time.
    fn expired(&mut self, attempt: Attempt) {
        if attempt.recheck && flawed!(recheck_trusts_silence) {
            return self.finish(attempt);
        }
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

    /// How long the radio and the stack may each block: `wait`, no later than
    /// the next thing this joiner must do, and only for a port that is expected
    /// to speak. While both may, the stack blocks a slice and the radio not.
    fn waits(&self, wait: Wait) -> (Wait, Wait) {
        let slice = self.after(SLICE);
        let (radio, stack, due) = match self.phase {
            Phase::Scanning { end, .. } => (true, false, Some(end)),
            Phase::Joining(a) if a.stage < Stage::Address => {
                (true, false, Some(a.stage_end.min(a.end)))
            }
            Phase::Joining(a) => (false, true, Some(a.stage_end.min(a.end).min(slice))),
            Phase::Up(_) => (false, true, Some(slice)),
            Phase::Waiting { .. } | Phase::Idle => (false, false, None),
        };
        let due = match (due, self.pending) {
            (Some(due), Some((_, _, retry))) => Some(due.min(retry)),
            (due, _) => due,
        };
        let wait = match (wait, due) {
            (Wait::Until(asked), Some(due)) => Wait::Until(asked.min(due)),
            (wait, _) => wait,
        };
        if flawed!(blocks_on_both) {
            return (wait, wait);
        }
        let only = |speaks| if speaks { wait } else { Wait::NoWait };
        (only(radio), only(stack))
    }

    /// A port that blocked past a deadline brought its answer too late: the
    /// deadline is judged first. The event is then read for what it still
    /// means, for a loss is never late.
    fn expire_if_late(&mut self) {
        if !flawed!(events_before_deadlines) && self.overdue() {
            self.expire();
        }
    }

    fn poll(&mut self, wait: Wait) -> Option<JoinEvent> {
        // Deadlines first: an answer read after one does not count.
        if !flawed!(events_before_deadlines) {
            self.on_time();
        }
        let (mut radio, mut stack) = self.waits(wait);
        for _ in 0..DRAIN {
            if self.queued > 0 {
                break;
            }
            // Only the first read of a call may block.
            match self
                .station
                .next_event(core::mem::replace(&mut radio, Wait::NoWait))
            {
                Ok(Some(event)) => {
                    self.expire_if_late();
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
            if self.queued > 0 {
                break;
            }
            match self
                .address
                .next_event(core::mem::replace(&mut stack, Wait::NoWait))
            {
                Ok(Some(event)) => {
                    self.expire_if_late();
                    self.on_address(event);
                }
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

/// How an attempt that did not succeed is told.
fn ended_event(attempt: Attempt, ended: JoinFailure) -> JoinEvent {
    match attempt.kind {
        _ if attempt.recheck => JoinEvent::Rechecked(Err(ended)),
        Kind::Trial => JoinEvent::Failed(ended),
        Kind::Restore => restore_failed(ended),
    }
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
        let resume = match self.phase {
            Phase::Waiting { until } => Some(until),
            _ => None,
        };
        self.phase = Phase::Scanning {
            end: self.after(SCAN_LIMIT),
            entries: 0,
            resume,
        };
        self.call(Call::Scan, 1);
        Ok(())
    }

    fn begin(&mut self, candidate: &Credentials, checks: Checks) -> Result<(), JoinError> {
        self.accepting()?;
        if matches!(self.phase, Phase::Joining(a) if a.kind == Kind::Trial && !a.recheck) {
            return Err(JoinError::Busy);
        }
        self.clear()?;
        self.backoff = FIRST_BACKOFF;
        self.credentials = Some(candidate.clone());
        self.attempt(Kind::Trial, checks, candidate.security());
        Ok(())
    }

    fn restore(&mut self, committed: Option<&Credentials>) -> Result<(), JoinError> {
        self.accepting()?;
        self.clear()?;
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

    fn recheck(&mut self) -> Result<(), JoinError> {
        self.accepting()?;
        let Phase::Up(mut attempt) = self.phase else {
            return Err(JoinError::NotReady);
        };
        attempt.recheck = true;
        attempt.warnings = Warnings::NONE;
        attempt.stage = Stage::Address;
        attempt.stage_end = self.after(Duration::from_secs(Stage::Address.limit_seconds()));
        attempt.end = self.after(TRIAL_LIMIT);
        self.phase = Phase::Joining(attempt);
        if flawed!(recheck_skips_probes) {
            self.finish(attempt);
            return Ok(());
        }
        // Answers already waiting are to earlier questions and do not count;
        // a regression among them does.
        for _ in 0..DRAIN {
            match self.address.next_event(Wait::NoWait) {
                Ok(Some(event @ AddressEvent::Regressed(_))) => self.on_address(event),
                Ok(Some(_)) => {}
                Ok(None) => break,
                // A stack that cannot be read may be hiding a regression.
                Err(_) => {
                    if !flawed!(drain_error_is_silence) {
                        self.end(ErrorCode::Internal, Confidence::Reported);
                    }
                    break;
                }
            }
        }
        if !matches!(self.phase, Phase::Joining(a) if a.recheck) {
            return Ok(());
        }
        self.call(Call::Probe(Stage::Address), 1);
        Ok(())
    }

    fn leave(&mut self) -> Result<(), JoinError> {
        self.accepting()?;
        self.clear()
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
