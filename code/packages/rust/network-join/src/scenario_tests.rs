//! The fault matrix: inject, assert the handling, clear the fault and assert
//! recovery. And the refusals and edges of the port.

use core::time::Duration;
use std::format;
use std::vec;
use std::vec::Vec;

use mono_clock::{MonoClock, SimClock, Ticks, Wait};

use crate::fake::{Access, Answer, FakeAddress, FakeStation};
use crate::*;

pub(crate) type Join = Joiner<FakeStation<SimClock>, FakeAddress<SimClock>, SimClock>;

pub(crate) const PASS: &[u8] = b"correct horse";

pub(crate) fn healthy() -> (Join, SimClock) {
    let clock = SimClock::new();
    let mut station = FakeStation::new(clock.clone());
    station.add(Access::new(b"lab", Security::Wpa2Personal, PASS));
    let address = FakeAddress::new(clock.clone());
    (Joiner::new(station, address, clock.clone()), clock)
}

pub(crate) fn wanted() -> Credentials {
    Credentials::new(b"lab", Security::Wpa2Personal, PASS, false).expect("valid")
}

/// Everything said during `seconds`, asking every 10 ms of simulated time.
pub(crate) fn run(join: &mut Join, clock: &SimClock, millis: u64) -> Vec<JoinEvent> {
    let mut said = Vec::new();
    for _ in 0..=millis / 10 {
        while let Ok(Some(event)) = join.next_event(Wait::NoWait) {
            said.push(event);
        }
        clock.advance(Duration::from_millis(10));
    }
    said
}

/// The results of joins among events.
pub(crate) fn results(said: &[JoinEvent]) -> Vec<JoinEvent> {
    said.iter()
        .copied()
        .filter(|e| matches!(e, JoinEvent::Joined { .. } | JoinEvent::Failed(_)))
        .collect()
}

fn outcome(join: &mut Join, clock: &SimClock, checks: Checks) -> JoinEvent {
    join.begin(&wanted(), checks).expect("accepted");
    let said = run(join, clock, 90_000);
    let results = results(&said);
    assert_eq!(results.len(), 1, "exactly one result: {said:?}");
    results[0]
}

fn failed_with(event: JoinEvent) -> (ErrorCode, Stage, Confidence) {
    match event {
        JoinEvent::Failed(f) => (f.error, f.stage, f.confidence),
        other => panic!("not a failure: {other:?}"),
    }
}

fn joins(join: &mut Join, clock: &SimClock) {
    let event = outcome(join, clock, Checks::REACHABILITY.with(Checks::DNS));
    assert!(matches!(event, JoinEvent::Joined { .. }), "{event:?}");
}

fn net(error: NetworkError) -> ErrorCode {
    ErrorCode::Network(error)
}

/// Inject a fault into the radio, see the failure, undo it and join.
fn radio_fault(inject: impl Fn(&mut Access), expected: (ErrorCode, Stage, Confidence)) {
    let (mut join, clock) = healthy();
    let sound = *join.station().access(0).expect("present");
    inject(join.station().access(0).expect("present"));
    let event = outcome(&mut join, &clock, Checks::NONE);
    assert_eq!(failed_with(event), expected);
    assert_eq!(
        join.address().started,
        [0; 6],
        "no address step: link never up"
    );
    *join.station().access(0).expect("present") = sound;
    joins(&mut join, &clock);
}

#[test]
fn association_and_handshake_faults() {
    use Confidence::{Inferred, Reported};
    use NetworkError::*;
    use Stage::{Associate, KeyHandshake};
    radio_fault(
        |a| a.up = false,
        (net(NetworkNotFound), Associate, Reported),
    );
    radio_fault(
        |a| *a = Access::new(b"lab", Security::Wpa2Personal, b"something else"),
        (net(WrongCredentials), KeyHandshake, Inferred),
    );
    radio_fault(
        |a| a.silent_handshake = true,
        (ErrorCode::Timeout(KeyHandshake), KeyHandshake, Reported),
    );
    radio_fault(
        |a| a.silent = true,
        (ErrorCode::Timeout(Associate), Associate, Reported),
    );
    for reason in [ApRejected, ApCapacity] {
        radio_fault(
            |a| a.refuses = Some(reason),
            (net(reason), Associate, Reported),
        );
    }
    radio_fault(|a| a.signal = -95, (net(WeakSignal), Associate, Reported));
    for weaker in [
        (|a: &mut Access| a.security = Security::Open) as fn(&mut Access),
        |a| a.hides_security = true,
        |a| {
            a.security = Security::Wpa3Personal;
            a.protects_management = false;
        },
    ] {
        radio_fault(
            weaker,
            (net(SecurityModeUnsupported), KeyHandshake, Reported),
        );
    }
}

#[test]
fn address_faults() {
    use NetworkError::*;
    for (answer, error) in [
        (Answer::Silence, AddressTimeout),
        (Answer::With(ProbeResult::Failed), AddressTimeout),
        (Answer::With(ProbeResult::Refused), AddressRefused),
        (Answer::With(ProbeResult::Conflict), AddressConflict),
    ] {
        let (mut join, clock) = healthy();
        join.address().answer(Stage::Address, answer);
        let event = outcome(&mut join, &clock, Checks::NONE);
        let (code, stage, _) = failed_with(event);
        assert_eq!((code, stage), (net(error), Stage::Address));
        join.address()
            .answer(Stage::Address, Answer::With(ProbeResult::Passed));
        joins(&mut join, &clock);
    }
}

/// Each later check: fatal when required, a warning when not.
#[test]
fn gateway_dns_and_reachability_faults() {
    use NetworkError::*;
    for (stage, check, error) in [
        (Stage::Gateway, Checks::GATEWAY, NoGateway),
        (Stage::Dns, Checks::DNS, DnsFailed),
        (Stage::Reachability, Checks::REACHABILITY, Unreachable),
    ] {
        for (answer, warning) in [
            (Answer::Silence, Warnings::NO_INTERNET),
            (Answer::With(ProbeResult::Failed), Warnings::NO_INTERNET),
            (
                Answer::With(ProbeResult::Captive),
                Warnings::CAPTIVE_PORTAL_SUSPECTED,
            ),
        ] {
            let (mut join, clock) = healthy();
            join.address().answer(stage, answer);
            match outcome(&mut join, &clock, check) {
                JoinEvent::Failed(f) => {
                    assert_eq!((f.error, f.stage), (net(error), stage));
                    assert_eq!(f.warnings, warning);
                }
                other => panic!("{other:?}"),
            }
            let event = outcome(&mut join, &clock, Checks::NONE);
            let expected = JoinEvent::Joined {
                security: Security::Wpa2Personal,
                warnings: warning,
            };
            assert_eq!(event, expected);
            join.address()
                .answer(stage, Answer::With(ProbeResult::Passed));
            joins(&mut join, &clock);
        }
    }
}

#[test]
fn a_slow_network_is_waited_for_within_limits() {
    let (mut join, clock) = healthy();
    join.station().delay = Duration::from_secs(14);
    join.address().delay = Duration::from_millis(4_900);
    joins(&mut join, &clock);
    join.station().delay = Duration::from_secs(16);
    let event = outcome(&mut join, &clock, Checks::NONE);
    assert_eq!(failed_with(event).0, ErrorCode::Timeout(Stage::Associate));
    join.station().delay = Duration::from_millis(10);
    join.address().delay = Duration::from_secs(21);
    let event = outcome(&mut join, &clock, Checks::NONE);
    assert_eq!(failed_with(event).0, net(NetworkError::AddressTimeout));
    join.address().delay = Duration::from_millis(10);
    joins(&mut join, &clock);
}

#[test]
fn a_driver_that_does_not_report_association() {
    let (mut join, clock) = healthy();
    join.station().reports_association = false;
    join.begin(&wanted(), Checks::NONE).unwrap();
    let said = run(&mut join, &clock, 1_000);
    let stages: Vec<Stage> = said
        .iter()
        .filter_map(|e| match e {
            JoinEvent::Stage(s) => Some(*s),
            _ => None,
        })
        .collect();
    use Stage::*;
    assert_eq!(
        stages,
        [Associate, KeyHandshake, Address, Gateway, Dns, Reachability]
    );
    assert_eq!(results(&said).len(), 1);
    // A second report of association changes nothing.
    join.restore(None).unwrap();
    join.station().reports_association = true;
    join.begin(&wanted(), Checks::NONE).unwrap();
    join.station().inject(StationEvent::Associated);
    join.station().inject(StationEvent::Associated);
    assert_eq!(results(&run(&mut join, &clock, 1_000)).len(), 1);
}

/// The link drops at each moment of a join, and after it.
#[test]
fn link_loss_at_any_time() {
    for after in [10, 20, 30, 40, 50, 60, 500] {
        let (mut join, clock) = healthy();
        join.begin(&wanted(), Checks::NONE).unwrap();
        let mut said = run(&mut join, &clock, after);
        let dropped = join.station().drop_link();
        said.extend(run(&mut join, &clock, 60_000));
        let lost: Vec<ErrorCode> = said
            .iter()
            .filter_map(|e| match e {
                JoinEvent::Failed(f) | JoinEvent::Lost(f) => Some(f.error),
                _ => None,
            })
            .collect();
        if dropped {
            assert_eq!(lost, [net(NetworkError::LinkLost)], "after {after}");
        }
        joins(&mut join, &clock);
    }
}

#[test]
fn a_required_check_that_regresses_is_a_loss() {
    for (stage, check, error) in [
        (Stage::Address, Checks::NONE, NetworkError::AddressTimeout),
        (Stage::Gateway, Checks::GATEWAY, NetworkError::NoGateway),
    ] {
        let (mut join, clock) = healthy();
        joins_with(&mut join, &clock, check);
        join.address().regress(stage);
        let said = run(&mut join, &clock, 100);
        assert!(
            matches!(said[..], [JoinEvent::Lost(f)] if f.error == net(error) && f.stage == stage)
        );
        joins(&mut join, &clock);
    }
    // An unrequired one, or one not yet reached, changes nothing.
    let (mut join, clock) = healthy();
    joins_with(&mut join, &clock, Checks::NONE);
    join.address().regress(Stage::Dns);
    join.address().regress(Stage::Associate);
    assert_eq!(run(&mut join, &clock, 100), []);
    join.begin(&wanted(), Checks::GATEWAY).unwrap();
    join.address().answer(Stage::Address, Answer::Silence);
    run(&mut join, &clock, 100);
    join.address().regress(Stage::Gateway);
    assert_eq!(run(&mut join, &clock, 100), []);
    // And one that was passed, during a later stage.
    join.address()
        .answer(Stage::Address, Answer::With(ProbeResult::Passed));
    join.address().answer(Stage::Dns, Answer::Silence);
    join.begin(&wanted(), Checks::GATEWAY).unwrap_err();
    join.leave().unwrap();
    join.begin(&wanted(), Checks::GATEWAY).unwrap();
    run(&mut join, &clock, 200);
    join.address().regress(Stage::Gateway);
    let said = run(&mut join, &clock, 100);
    assert_eq!(failed_with(said[0]).0, net(NetworkError::NoGateway));
}

fn joins_with(join: &mut Join, clock: &SimClock, checks: Checks) {
    let event = outcome(join, clock, checks);
    assert!(matches!(event, JoinEvent::Joined { .. }), "{event:?}");
}

#[test]
fn radio_reset_and_broken_stack() {
    // At each stage, then a new radio.
    for after in [0, 10, 20, 40, 500] {
        let (mut join, clock) = healthy();
        join.begin(&wanted(), Checks::NONE).unwrap();
        let mut said = run(&mut join, &clock, after);
        join.station().reset = true;
        said.extend(run(&mut join, &clock, 100));
        assert!(said.iter().any(|e| matches!(
            e,
            JoinEvent::Failed(f) | JoinEvent::Lost(f) if f.error == ErrorCode::RadioFault
        )));
        assert_eq!(join.next_event(Wait::NoWait), Err(JoinError::RadioFault));
        assert_eq!(join.start_scan(), Err(JoinError::RadioFault));
        assert_eq!(join.leave(), Err(JoinError::RadioFault));
        assert_eq!(join.restore(None), Err(JoinError::RadioFault));
        let mut fresh = FakeStation::new(clock.clone());
        fresh.add(Access::new(b"lab", Security::Wpa2Personal, PASS));
        join.replace_station(fresh);
        joins(&mut join, &clock);
    }
    // Reset noticed by the join call itself, and by a scan.
    let (mut join, clock) = healthy();
    join.station().busy = 1;
    join.begin(&wanted(), Checks::NONE).unwrap();
    join.station().reset = true;
    clock.advance(Duration::from_millis(100));
    let said = run(&mut join, &clock, 100);
    assert_eq!(failed_with(results(&said)[0]).0, ErrorCode::RadioFault);
    let (mut join, clock) = healthy();
    join.station().reset = true;
    join.start_scan().unwrap();
    assert_eq!(
        run(&mut join, &clock, 100),
        [JoinEvent::ScanDone(ScanState::Failed)]
    );
    assert_eq!(join.start_scan(), Err(JoinError::RadioFault));
    // A call that fails without a reset.
    let (mut join, clock) = healthy();
    join.station().broken = true;
    let event = outcome(&mut join, &clock, Checks::NONE);
    assert_eq!(failed_with(event).0, ErrorCode::RadioFault);
    join.station().broken = false;
    joins(&mut join, &clock);
    // The IP stack: refusing to start, and failing to be read.
    join.address().broken = true;
    let event = outcome(&mut join, &clock, Checks::NONE);
    assert_eq!(failed_with(event).0, ErrorCode::Internal);
    join.address().broken = false;
    joins(&mut join, &clock);
    join.address().broken = true;
    let said = run(&mut join, &clock, 100);
    assert!(matches!(said[..], [JoinEvent::Lost(f)] if f.error == ErrorCode::Internal));
    join.address().broken = false;
    joins(&mut join, &clock);
}

#[test]
fn busy_is_retried_three_times_in_all() {
    for port in [0, 1] {
        let (mut join, clock) = healthy();
        let set = |join: &mut Join, busy| match port {
            0 => join.station().busy = busy,
            _ => join.address().busy = busy,
        };
        set(&mut join, 2);
        joins(&mut join, &clock);
        set(&mut join, 3);
        let event = outcome(&mut join, &clock, Checks::NONE);
        let expected = [ErrorCode::RadioFault, ErrorCode::Internal][port];
        assert_eq!(failed_with(event).0, expected);
        assert_eq!((join.station().busy, join.address().busy), (0, 0));
        joins(&mut join, &clock);
    }
    // While the join is not accepted, the radio's events are nobody's.
    let (mut join, clock) = healthy();
    join.station().busy = 1;
    join.begin(&wanted(), Checks::NONE).unwrap();
    join.station().inject(StationEvent::JoinFailed {
        reason: NetworkError::ApRejected,
        confidence: Confidence::Reported,
    });
    assert!(matches!(
        results(&run(&mut join, &clock, 1_000))[..],
        [JoinEvent::Joined { .. }]
    ));
    // Nor does the stack answer a step that was not accepted.
    join.leave().unwrap();
    join.address().busy = 1;
    join.begin(&wanted(), Checks::NONE).unwrap();
    run(&mut join, &clock, 20);
    join.address()
        .inject(AddressEvent::Done(Stage::Address, ProbeResult::Refused));
    assert!(matches!(
        results(&run(&mut join, &clock, 1_000))[..],
        [JoinEvent::Joined { .. }]
    ));
    // A step never accepted is not sent again after its deadline.
    join.leave().unwrap();
    join.begin(&wanted(), Checks::NONE).unwrap();
    join.address().answer(Stage::Reachability, Answer::Silence);
    run(&mut join, &clock, 50);
    join.address().busy = 1;
    run(&mut join, &clock, 1_000);
    clock.advance(Duration::from_secs(20));
    let started = join.address().started;
    run(&mut join, &clock, 1_000);
    assert_eq!(join.address().started, started);
}

#[test]
fn restore_succeeds_fails_and_is_retried_with_back_off() {
    let (mut join, clock) = healthy();
    join.restore(None).unwrap();
    assert_eq!(run(&mut join, &clock, 100), [JoinEvent::Restored]);
    join.restore(Some(&wanted())).unwrap();
    assert_eq!(run(&mut join, &clock, 100), [JoinEvent::Restored]);
    assert_eq!(join.address().started, [0, 0, 1, 0, 0, 0]);
    // Lost later: reported, then restored again.
    join.station().drop_link();
    let said = run(&mut join, &clock, 6_000);
    assert!(matches!(said[0], JoinEvent::Lost(f) if f.error == net(NetworkError::LinkLost)));
    assert_eq!(said[1..], [JoinEvent::Restored]);
    // The old network is gone.
    join.station().access(0).unwrap().up = false;
    join.restore(Some(&wanted())).unwrap();
    let start = clock.now();
    let mut at = Vec::new();
    while at.len() < 10 {
        for event in run(&mut join, &clock, 0) {
            match event {
                JoinEvent::RestoreFailed(f) => {
                    assert!(f.warnings.has(Warnings::RESTORE_FAILED));
                    at.push(clock.now().saturating_since(start).as_secs());
                }
                other => panic!("{other:?}"),
            }
        }
    }
    let gaps: Vec<u64> = at.windows(2).map(|w| w[1] - w[0]).collect();
    assert_eq!(gaps, [5, 10, 20, 40, 80, 160, 300, 300, 300]);
    // A scan is still possible, and the retries go on after it.
    join.start_scan().unwrap();
    let said = run(&mut join, &clock, 100);
    assert_eq!(said, [JoinEvent::ScanDone(ScanState::Done)]);
    join.station().access(0).unwrap().up = true;
    assert_eq!(run(&mut join, &clock, 301_000), [JoinEvent::Restored]);
    // Stopping ends the retries.
    join.station().access(0).unwrap().up = false;
    join.restore(Some(&wanted())).unwrap();
    run(&mut join, &clock, 100);
    join.leave().unwrap();
    let joins_so_far = join.station().joins;
    assert_eq!(run(&mut join, &clock, 400_000), []);
    assert_eq!(join.station().joins, joins_so_far);
}

#[test]
fn a_restore_ends_within_thirty_seconds_and_keeps_the_floor() {
    let (mut join, clock) = healthy();
    join.station().delay = Duration::from_secs(14);
    join.address().delay = Duration::from_secs(19);
    join.restore(Some(&wanted())).unwrap();
    let said = run(&mut join, &clock, 30_100);
    assert!(matches!(said[..], [JoinEvent::RestoreFailed(f)]
        if f.error == ErrorCode::Timeout(Stage::Address)));
    let (mut join, clock) = healthy();
    join.station().access(0).unwrap().security = Security::Open;
    join.restore(Some(&wanted())).unwrap();
    let said = run(&mut join, &clock, 100);
    assert!(matches!(said[..], [JoinEvent::RestoreFailed(f)]
        if f.error == net(NetworkError::SecurityModeUnsupported)));
    assert_eq!(join.address().started, [0; 6]);
}

#[test]
fn one_thing_at_a_time_and_every_request_is_answered() {
    let (mut join, clock) = healthy();
    join.begin(&wanted(), Checks::NONE).unwrap();
    assert_eq!(join.begin(&wanted(), Checks::NONE), Err(JoinError::Busy));
    assert_eq!(join.start_scan(), Err(JoinError::Busy));
    join.leave().unwrap();
    let said = run(&mut join, &clock, 100);
    assert_eq!(failed_with(said[1]).0, ErrorCode::Cancelled);
    // A restore given up for a new candidate says so.
    join.restore(Some(&wanted())).unwrap();
    join.begin(&wanted(), Checks::NONE).unwrap();
    let said = run(&mut join, &clock, 1_000);
    assert!(matches!(said[0], JoinEvent::RestoreFailed(f) if f.error == ErrorCode::Cancelled));
    assert_eq!(results(&said).len(), 1);
    assert_eq!(join.start_scan(), Err(JoinError::Busy), "joined");
    join.leave().unwrap();
    // A scan given up for a join fails; unread events hold up new requests.
    join.start_scan().unwrap();
    join.begin(&wanted(), Checks::NONE).unwrap();
    join.restore(None).unwrap();
    join.begin(&wanted(), Checks::NONE).unwrap();
    assert_eq!(join.restore(None), Err(JoinError::Busy));
    assert_eq!(join.start_scan(), Err(JoinError::Busy));
    assert_eq!(join.begin(&wanted(), Checks::NONE), Err(JoinError::Busy));
    assert_eq!(join.leave(), Err(JoinError::Busy));
    let said = run(&mut join, &clock, 100);
    assert_eq!(said[0], JoinEvent::ScanDone(ScanState::Failed));
    assert_eq!(failed_with(said[2]).0, ErrorCode::Cancelled);
    assert_eq!(said[3], JoinEvent::Restored);
    assert_eq!(results(&said).len(), 2, "each candidate answered");
}

#[test]
fn scans() {
    let (mut join, clock) = healthy();
    let mut other = Access::new(b"", Security::Open, b"");
    other.signal = -85;
    join.station().add(other);
    join.station()
        .add(Access::new(b"new", Security::Wpa3Personal, PASS));
    join.start_scan().unwrap();
    let said = run(&mut join, &clock, 100);
    assert_eq!(said.len(), 4);
    assert!(matches!(said[2], JoinEvent::ScanEntry(e) if e.security == ScanSecurity::Wpa3Personal));
    assert_eq!(said[3], JoinEvent::ScanDone(ScanState::Done));
    // The driver says it failed; the driver never says; the call fails.
    join.station().scan_hangs = true;
    join.start_scan().unwrap();
    join.station().inject(StationEvent::ScanDone(false));
    let said = run(&mut join, &clock, 100);
    assert_eq!(said.last(), Some(&JoinEvent::ScanDone(ScanState::Failed)));
    join.start_scan().unwrap();
    let said = run(&mut join, &clock, 16_000);
    assert_eq!(said.last(), Some(&JoinEvent::ScanDone(ScanState::Failed)));
    join.station().broken = true;
    join.start_scan().unwrap();
    assert_eq!(
        run(&mut join, &clock, 100),
        [JoinEvent::ScanDone(ScanState::Failed)]
    );
    join.station().broken = false;
    join.station().scan_hangs = false;
    join.start_scan().unwrap();
    assert_eq!(run(&mut join, &clock, 100).len(), 4);
}

/// `next_event` asks its ports to wait no longer than the next deadline.
#[test]
fn waits_are_cut_to_the_next_deadline() {
    struct Records(SimClock, Vec<Wait>);
    impl StationPort for Records {
        fn scan(&mut self) -> Result<(), PortError> {
            Ok(())
        }
        fn join(&mut self, _: &Credentials) -> Result<(), PortError> {
            match self.0.now() {
                Ticks(0) => Err(PortError::Busy),
                _ => Ok(()),
            }
        }
        fn leave(&mut self) -> Result<(), PortError> {
            Ok(())
        }
        fn next_event(&mut self, wait: Wait) -> Result<Option<StationEvent>, PortError> {
            self.1.push(wait);
            Ok(None)
        }
    }
    let clock = SimClock::new();
    let station = Records(clock.clone(), vec![]);
    let mut join = Joiner::new(station, FakeAddress::new(clock.clone()), clock.clone());
    let far = Wait::Until(Ticks(1_000_000_000));
    join.next_event(far).unwrap();
    join.start_scan().unwrap();
    join.next_event(far).unwrap();
    join.begin(&wanted(), Checks::NONE).unwrap();
    while join.next_event(Wait::NoWait).unwrap().is_some() {}
    join.next_event(far).unwrap();
    clock.advance(Duration::from_millis(100));
    join.next_event(far).unwrap();
    join.next_event(far).unwrap();
    join.restore(Some(&wanted())).unwrap();
    while join.next_event(far).unwrap().is_some() {}
    let waits = &join.station().1;
    assert_eq!(waits[0], Wait::NoWait, "idle");
    assert_eq!(waits[1], Wait::Until(Ticks(15_000_000)), "scan");
    assert!(waits.contains(&Wait::NoWait));
    assert!(waits.contains(&Wait::Until(Ticks(100_000))), "the retry");
    assert!(waits.contains(&Wait::Until(Ticks(15_100_000))), "the stage");
}

/// Numbers and states are PRV00 section 20's.
#[test]
fn golden_numbers() {
    use NetworkError::*;
    let network = [
        NetworkNotFound,
        WrongCredentials,
        SecurityModeUnsupported,
        ApRejected,
        ApCapacity,
        WeakSignal,
        AddressTimeout,
        AddressRefused,
        AddressConflict,
        NoGateway,
        DnsFailed,
        Unreachable,
        LinkLost,
    ];
    for (n, error) in network.into_iter().enumerate() {
        assert_eq!(net(error).code(), 0x0201 + n as u16);
    }
    use Stage::*;
    let stages = [Associate, KeyHandshake, Address, Gateway, Dns, Reachability];
    for (n, stage) in stages.into_iter().enumerate() {
        assert_eq!(stage as u8, 1 + n as u8);
        assert_eq!(ErrorCode::Timeout(stage).code(), 0x0411 + n as u16);
    }
    let limits: Vec<u64> = stages.iter().map(|s| s.limit_seconds()).collect();
    assert_eq!(limits, [15, 10, 20, 5, 10, 10]);
    assert_eq!(ErrorCode::RadioFault.code(), 0x0304);
    assert_eq!(ErrorCode::Internal.code(), 0x0307);
    assert_eq!(ErrorCode::Cancelled.code(), 0x0401);
    assert_eq!(JoinError::Malformed.code(), 0x0103);
    assert_eq!(JoinError::Busy.code(), 0x0106);
    assert_eq!(JoinError::RadioFault.code(), 0x0304);
    assert_eq!(JoinError::NotReady.code(), 0x010C);
    assert_eq!(JoinError::Internal.code(), 0x0307);
    let warnings = [
        Warnings::NO_INTERNET,
        Warnings::CAPTIVE_PORTAL_SUSPECTED,
        Warnings::WEAK_SIGNAL,
        Warnings::RESTORE_FAILED,
    ];
    assert_eq!(warnings.map(Warnings::bits), [1, 2, 4, 8]);
    assert_eq!(
        [Confidence::Reported as u8, Confidence::Inferred as u8],
        [1, 2]
    );
    assert_eq!(
        [
            Security::Open as u8,
            Security::Wpa2Personal as u8,
            Security::Wpa3Personal as u8
        ],
        [0, 1, 2]
    );
    assert_eq!(ScanSecurity::Other as u8, 3);
    assert_eq!(
        [
            ScanState::Running as u8,
            ScanState::Done as u8,
            ScanState::Failed as u8
        ],
        [1, 2, 3]
    );
    assert_eq!(
        Checks::GATEWAY
            .with(Checks::DNS)
            .with(Checks::REACHABILITY)
            .byte(),
        7
    );
    use NetworkState::*;
    for bits in 0..16u8 {
        let [fault, trial, committed, connected] = [8, 4, 2, 1].map(|b| bits & b != 0);
        let expected = if fault {
            StorageFault
        } else if trial {
            Trial
        } else if !committed {
            NoCredentials
        } else if connected {
            Connected
        } else {
            NotConnected
        };
        assert_eq!(network_state(fault, trial, committed, connected), expected);
    }
    assert_eq!(
        [NoCredentials, Connected, NotConnected, Trial, StorageFault].map(|s| s as u8),
        [1, 2, 3, 4, 5]
    );
}

#[test]
fn credentials_are_checked_and_never_printed() {
    let new = |ssid: &[u8], security, pass: &[u8]| Credentials::new(ssid, security, pass, true);
    use Security::*;
    let hex = [b'a'; 64];
    assert!(new(b"n", Open, b"").is_ok());
    assert!(new(b"n", Wpa2Personal, &[b'~'; 8]).is_ok());
    assert!(new(b"n", Wpa3Personal, &[b' '; 63]).is_ok());
    assert!(new(b"n", Wpa2Personal, &hex).unwrap().hidden());
    for bad in [
        new(b"", Open, b""),
        new(&[1; 33], Open, b""),
        new(b"n", Open, b"12345678"),
        new(b"n", Wpa2Personal, b"1234567"),
        new(b"n", Wpa2Personal, b"1234567\n"),
        new(b"n", Wpa2Personal, &[b'g'; 64]),
        new(b"n", Wpa3Personal, &hex),
        new(b"n", Wpa2Personal, &[b'a'; 65]),
    ] {
        assert_eq!(bad.unwrap_err(), JoinError::Malformed);
    }
    let text = format!("{:?}", wanted());
    assert_eq!(text, "Credentials(Ssid(3 bytes), Wpa2Personal)");
    assert_eq!(format!("{}", JoinError::Busy), "network join: Busy");
    assert_eq!(Ssid::new(&[0; 33]), None);
    assert_eq!(Checks::from_byte(8), Err(JoinError::Malformed));
    assert_eq!(Checks::from_byte(7).map(Checks::byte), Ok(7));
    let long = Access::new(&[1; 40], Open, &[2; 80]);
    assert_eq!(long.ssid.as_bytes(), b"");
}

#[test]
fn the_fake_has_bounds() {
    let (mut join, _) = healthy();
    for _ in 1..80 {
        assert!(join
            .station()
            .add(Access::new(b"x", Security::Open, b""))
            .is_some());
    }
    assert_eq!(
        join.station().add(Access::new(b"x", Security::Open, b"")),
        None
    );
    assert!(join.station().access(80).is_none());
    assert!(!join.station().drop_link());
    for _ in 0..200 {
        join.station().inject(StationEvent::Left);
    }
}

fn rechecks(said: &[JoinEvent]) -> Vec<Result<(), (ErrorCode, Stage)>> {
    said.iter()
        .filter_map(|e| match e {
            JoinEvent::Rechecked(r) => Some(r.map_err(|f| (f.error, f.stage))),
            _ => None,
        })
        .collect()
}

/// A radio that will not leave: nothing new, and nothing called restored.
#[test]
fn a_leave_that_fails() {
    for request in 0..3 {
        let (mut join, clock) = healthy();
        joins(&mut join, &clock);
        join.station().leave_fails = true;
        let refused = match request {
            0 => join.begin(&wanted(), Checks::NONE),
            1 => join.restore(None),
            _ => join.leave(),
        };
        assert_eq!(refused, Err(JoinError::RadioFault));
        // The address was given up, so the joined network is lost.
        assert!(matches!(join.next_event(Wait::NoWait),
            Ok(Some(JoinEvent::Lost(f))) if f.error == ErrorCode::RadioFault));
        assert_eq!(join.next_event(Wait::NoWait), Err(JoinError::RadioFault));
        assert_eq!(join.restore(Some(&wanted())), Err(JoinError::RadioFault));
        assert_eq!(join.station().joins, 1);
        let mut fresh = FakeStation::new(clock.clone());
        fresh.add(Access::new(b"lab", Security::Wpa2Personal, PASS));
        join.replace_station(fresh);
        joins(&mut join, &clock);
    }
}

/// An address that will not be given up: nothing new until it is.
#[test]
fn a_release_that_fails() {
    let (mut join, clock) = healthy();
    joins(&mut join, &clock);
    join.address().release_fails = true;
    assert_eq!(
        join.begin(&wanted(), Checks::NONE),
        Err(JoinError::Internal)
    );
    assert_eq!(join.restore(None), Err(JoinError::Internal));
    assert_eq!(join.restore(Some(&wanted())), Err(JoinError::Internal));
    assert_eq!(join.leave(), Err(JoinError::Internal));
    assert_eq!(run(&mut join, &clock, 100), []);
    join.address().release_fails = false;
    joins(&mut join, &clock);
    // A restore that is waiting does not join over it either.
    join.restore(Some(&wanted())).unwrap();
    run(&mut join, &clock, 100);
    join.address().release_fails = true;
    join.station().drop_link();
    let before = join.station().joins;
    let said = run(&mut join, &clock, 6_000);
    assert!(
        matches!(said[..], [JoinEvent::Lost(_), JoinEvent::RestoreFailed(f)]
        if f.error == ErrorCode::Internal)
    );
    assert_eq!(join.station().joins, before);
    join.address().release_fails = false;
    assert_eq!(run(&mut join, &clock, 11_000), [JoinEvent::Restored]);
}

#[test]
fn replacing_the_radio_ends_what_was_in_progress() {
    let fresh = |clock: &SimClock| {
        let mut station = FakeStation::new(clock.clone());
        station.add(Access::new(b"lab", Security::Wpa2Personal, PASS));
        station
    };
    // A candidate.
    let (mut join, clock) = healthy();
    join.begin(&wanted(), Checks::NONE).unwrap();
    join.replace_station(fresh(&clock));
    let said = run(&mut join, &clock, 1_000);
    assert_eq!(failed_with(results(&said)[0]).0, ErrorCode::RadioFault);
    assert_eq!(results(&said).len(), 1);
    assert_eq!(join.station().joins, 0, "the candidate is gone");
    // A restore under way, and one that had succeeded: retried on the new one.
    for millis in [0, 100] {
        join.restore(Some(&wanted())).unwrap();
        let mut said = run(&mut join, &clock, millis);
        join.replace_station(fresh(&clock));
        said.extend(run(&mut join, &clock, 6_000));
        assert!(said.iter().any(|e| matches!(
            e,
            JoinEvent::RestoreFailed(f) | JoinEvent::Lost(f) if f.error == ErrorCode::RadioFault
        )));
        assert_eq!(said.last(), Some(&JoinEvent::Restored), "after {millis}");
    }
    // A scan.
    join.leave().unwrap();
    join.start_scan().unwrap();
    join.replace_station(fresh(&clock));
    let said = run(&mut join, &clock, 100);
    assert_eq!(said, [JoinEvent::ScanDone(ScanState::Failed)]);
}

/// An hour between two polls, at any moment of a join, required checks or not.
#[test]
fn an_hour_between_polls_only_expires() {
    for before in [0, 10, 20, 30, 40, 50] {
        let (mut join, clock) = healthy();
        join.begin(&wanted(), Checks::NONE).unwrap();
        let mut said = run(&mut join, &clock, before);
        let done = !results(&said).is_empty();
        clock.advance(Duration::from_secs(3_600));
        said.extend(run(&mut join, &clock, 100));
        if !done {
            let (error, stage, _) = failed_with(results(&said)[0]);
            assert_eq!(error, ErrorCode::Timeout(stage), "after {before}");
        }
        assert_eq!(results(&said).len(), 1);
    }
    // A scan too.
    let (mut join, clock) = healthy();
    join.start_scan().unwrap();
    clock.advance(Duration::from_secs(3_600));
    assert_eq!(
        run(&mut join, &clock, 100),
        [JoinEvent::ScanDone(ScanState::Failed)]
    );
}

/// Every check silent but none required: each runs its limit and the join
/// still ends well inside the whole limit.
#[test]
fn silent_unrequired_checks_fit_in_the_whole_limit() {
    let (mut join, clock) = healthy();
    join.station().delay = Duration::from_secs(14);
    join.address().delay = Duration::from_secs(19);
    for stage in [Stage::Gateway, Stage::Dns, Stage::Reachability] {
        join.address().answer(stage, Answer::Silence);
    }
    let event = outcome(&mut join, &clock, Checks::NONE);
    assert!(matches!(event, JoinEvent::Joined { .. }), "{event:?}");
}

/// A port that blocks for as long as it may, then answers.
struct Blocking(SimClock, FakeStation<SimClock>);

impl StationPort for Blocking {
    fn scan(&mut self) -> Result<(), PortError> {
        self.1.scan()
    }
    fn join(&mut self, candidate: &Credentials) -> Result<(), PortError> {
        self.1.join(candidate)
    }
    fn leave(&mut self) -> Result<(), PortError> {
        self.1.leave()
    }
    fn next_event(&mut self, wait: Wait) -> Result<Option<StationEvent>, PortError> {
        if let Wait::Until(until) = wait {
            self.0.advance(until.saturating_since(self.0.now()));
        }
        self.1.next_event(wait)
    }
}

/// An answer that comes back from a blocking read after the deadline is late.
#[test]
fn a_blocked_read_past_the_deadline_is_too_late() {
    let clock = SimClock::new();
    let mut station = FakeStation::new(clock.clone());
    station.add(Access::new(b"lab", Security::Wpa2Personal, PASS));
    let station = Blocking(clock.clone(), station);
    let mut join = Joiner::new(station, FakeAddress::new(clock.clone()), clock.clone());
    join.begin(&wanted(), Checks::NONE).unwrap();
    while join.next_event(Wait::NoWait).unwrap().is_some() {}
    let far = Wait::Until(Ticks(u64::MAX));
    let event = join.next_event(far).unwrap();
    assert!(matches!(event, Some(JoinEvent::Failed(f))
        if f.error == ErrorCode::Timeout(Stage::Associate)));
}

#[test]
fn recheck_passes_only_if_everything_required_does() {
    let (mut join, clock) = healthy();
    assert_eq!(join.recheck(), Err(JoinError::NotReady));
    let checks = Checks::GATEWAY.with(Checks::REACHABILITY);
    joins_with(&mut join, &clock, checks);
    let before = join.address().started;
    join.recheck().unwrap();
    assert_eq!(join.recheck(), Err(JoinError::NotReady), "one at a time");
    assert_eq!(join.start_scan(), Err(JoinError::Busy));
    let said = run(&mut join, &clock, 1_000);
    assert_eq!(said, [JoinEvent::Rechecked(Ok(()))]);
    let asked: Vec<u32> = join
        .address()
        .started
        .iter()
        .zip(before)
        .map(|(now, then)| now - then)
        .collect();
    assert_eq!(asked, [0, 0, 1, 1, 0, 1], "only what was required");

    for (stage, answer, error) in [
        (
            Stage::Address,
            Answer::Silence,
            NetworkError::AddressTimeout,
        ),
        (
            Stage::Gateway,
            Answer::With(ProbeResult::Failed),
            NetworkError::NoGateway,
        ),
        (
            Stage::Reachability,
            Answer::Silence,
            NetworkError::Unreachable,
        ),
    ] {
        let (mut join, clock) = healthy();
        joins_with(&mut join, &clock, checks);
        join.address().answer(stage, answer);
        join.recheck().unwrap();
        let said = run(&mut join, &clock, 40_000);
        assert_eq!(rechecks(&said), [Err((net(error), stage))]);
        assert_eq!(join.recheck(), Err(JoinError::NotReady), "the link is down");
    }
}

/// Everything else that can happen around a recheck.
#[test]
fn recheck_is_answered_once() {
    let up = |checks| {
        let (mut join, clock) = healthy();
        joins_with(&mut join, &clock, checks);
        (join, clock)
    };
    let lost = net(NetworkError::LinkLost);
    // The link goes, before or during.
    for before in [true, false] {
        let (mut join, clock) = up(Checks::NONE);
        if before {
            join.station().drop_link();
        }
        join.recheck().unwrap();
        if !before {
            join.station().drop_link();
        }
        let said = run(&mut join, &clock, 1_000);
        assert_eq!(rechecks(&said), [Err((lost, Stage::Address))]);
    }
    // A regression already waiting, and one of a check not yet asked again.
    let (mut join, clock) = up(Checks::DNS);
    join.address().regress(Stage::Dns);
    join.recheck().unwrap();
    let said = run(&mut join, &clock, 1_000);
    assert_eq!(
        rechecks(&said),
        [Err((net(NetworkError::DnsFailed), Stage::Dns))]
    );
    assert_eq!(said.len(), 1, "one event says it");
    let (mut join, clock) = up(Checks::DNS);
    join.recheck().unwrap();
    join.address().regress(Stage::Dns);
    let said = run(&mut join, &clock, 1_000);
    assert_eq!(
        rechecks(&said),
        [Err((net(NetworkError::DnsFailed), Stage::Dns))]
    );
    // An old answer waiting does not count for the new question.
    let (mut join, clock) = up(Checks::NONE);
    join.address()
        .inject(AddressEvent::Done(Stage::Address, ProbeResult::Passed));
    join.address().answer(Stage::Address, Answer::Silence);
    join.recheck().unwrap();
    let said = run(&mut join, &clock, 21_000);
    assert_eq!(rechecks(&said).len(), 1);
    assert!(rechecks(&said)[0].is_err());
    // Given up, or the radio replaced, or an hour late.
    let (mut join, clock) = up(Checks::NONE);
    join.recheck().unwrap();
    join.begin(&wanted(), Checks::NONE).unwrap();
    let said = run(&mut join, &clock, 1_000);
    assert_eq!(
        rechecks(&said),
        [Err((ErrorCode::Cancelled, Stage::Address))]
    );
    join.recheck().unwrap();
    join.replace_station(FakeStation::new(clock.clone()));
    let said = run(&mut join, &clock, 100);
    assert_eq!(
        rechecks(&said),
        [Err((ErrorCode::RadioFault, Stage::Address))]
    );
    let (mut join, clock) = up(Checks::NONE);
    join.recheck().unwrap();
    clock.advance(Duration::from_secs(3_600));
    let said = run(&mut join, &clock, 100);
    assert_eq!(
        rechecks(&said),
        [Err((ErrorCode::Timeout(Stage::Address), Stage::Address))]
    );
    // A restored network can be checked, and a failure restores again.
    let (mut join, clock) = healthy();
    join.restore(Some(&wanted())).unwrap();
    run(&mut join, &clock, 100);
    join.recheck().unwrap();
    assert_eq!(run(&mut join, &clock, 100), [JoinEvent::Rechecked(Ok(()))]);
    join.address().answer(Stage::Address, Answer::Silence);
    join.recheck().unwrap();
    let said = run(&mut join, &clock, 21_000);
    assert!(rechecks(&said)[0].is_err());
    join.address()
        .answer(Stage::Address, Answer::With(ProbeResult::Passed));
    assert_eq!(run(&mut join, &clock, 11_000), [JoinEvent::Restored]);
}

/// A scan while a restore waits leaves its time alone.
#[test]
fn a_scan_does_not_put_off_a_restore() {
    let (mut join, clock) = healthy();
    join.station().access(0).unwrap().up = false;
    join.restore(Some(&wanted())).unwrap();
    run(&mut join, &clock, 100);
    for _ in 0..3 {
        join.start_scan().unwrap();
        run(&mut join, &clock, 1_000);
    }
    join.station().access(0).unwrap().up = true;
    assert_eq!(run(&mut join, &clock, 2_500), [JoinEvent::Restored]);
}

/// A loss read after an unrequired check ran out of time still counts.
#[test]
fn a_late_read_keeps_a_loss() {
    let clock = SimClock::new();
    let mut station = FakeStation::new(clock.clone());
    station.add(Access::new(b"lab", Security::Wpa2Personal, PASS));
    let station = Blocking(clock.clone(), station);
    let mut address = FakeAddress::new(clock.clone());
    address.answer(Stage::Gateway, Answer::Silence);
    let mut join = Joiner::new(station, address, clock.clone());
    join.begin(&wanted(), Checks::NONE).unwrap();
    for _ in 0..10 {
        while join.next_event(Wait::NoWait).unwrap().is_some() {}
        clock.advance(Duration::from_millis(10));
    }
    join.station().1.drop_link();
    clock.advance(Duration::from_millis(4_950));
    // The stack blocks a slice, past the gateway's limit.
    join.address().delay = Duration::ZERO;
    let mut said = Vec::new();
    while let Some(event) = join.next_event(Wait::NoWait).unwrap() {
        said.push(event);
    }
    said.extend(core::iter::from_fn(|| {
        join.next_event(Wait::Until(Ticks(u64::MAX))).unwrap()
    }));
    assert!(said.iter().any(|e| matches!(e, JoinEvent::Failed(f)
        if f.error == net(NetworkError::LinkLost))));
}

/// A weak signal is a warning, and a second word from the radio after the key
/// handshake changes nothing.
#[test]
fn weak_signal_and_late_words_of_the_radio() {
    let (mut join, clock) = healthy();
    join.station().access(0).unwrap().signal = -85;
    join.address().delay = Duration::from_secs(1);
    join.begin(&wanted(), Checks::NONE).unwrap();
    run(&mut join, &clock, 100);
    join.station().inject(StationEvent::Joined {
        negotiated: Negotiated::Unknown,
        weak_signal: false,
    });
    join.station().inject(StationEvent::JoinFailed {
        reason: NetworkError::ApRejected,
        confidence: Confidence::Reported,
    });
    let said = run(&mut join, &clock, 6_000);
    let expected = JoinEvent::Joined {
        security: Security::Wpa2Personal,
        warnings: Warnings::WEAK_SIGNAL,
    };
    assert_eq!(results(&said), [expected]);
}

fn each_request(join: &mut Join) -> [Result<(), JoinError>; 3] {
    [
        join.begin(&wanted(), Checks::NONE),
        join.restore(Some(&wanted())),
        join.leave(),
    ]
}

/// A refused request leaves a waiting restore waiting, and a join running.
#[test]
fn a_refused_request_changes_nothing() {
    for release in [true, false] {
        let set = |join: &mut Join, on| match release {
            true => join.address().release_fails = on,
            false => join.station().leave_fails = on,
        };
        let error = match release {
            true => JoinError::Internal,
            false => JoinError::RadioFault,
        };
        // A committed restore, waiting: it still retries and succeeds.
        let (mut join, clock) = healthy();
        join.station().access(0).unwrap().up = false;
        join.restore(Some(&wanted())).unwrap();
        run(&mut join, &clock, 100);
        set(&mut join, true);
        assert_eq!(each_request(&mut join), [Err(error); 3]);
        assert_eq!(run(&mut join, &clock, 100), []);
        set(&mut join, false);
        join.station().access(0).unwrap().up = true;
        assert_eq!(run(&mut join, &clock, 6_000), [JoinEvent::Restored]);
        // A candidate before it has an address: it goes on and joins.
        let (mut join, clock) = healthy();
        join.station().delay = Duration::from_secs(1);
        join.begin(&wanted(), Checks::NONE).unwrap();
        set(&mut join, true);
        assert_eq!(join.restore(None), Err(error));
        assert_eq!(join.leave(), Err(error));
        let said = run(&mut join, &clock, 3_000);
        assert!(matches!(results(&said)[..], [JoinEvent::Joined { .. }]));
    }
}

/// With an address already given up, or a radio that has ended, a refusal
/// cannot leave things as they were: it says what became of them.
#[test]
fn a_refusal_that_cannot_keep_things_says_so() {
    let (mut join, clock) = healthy();
    join.address().delay = Duration::from_secs(1);
    join.begin(&wanted(), Checks::NONE).unwrap();
    run(&mut join, &clock, 100);
    join.station().leave_fails = true;
    assert_eq!(join.leave(), Err(JoinError::RadioFault));
    let said = run(&mut join, &clock, 100);
    assert_eq!(failed_with(results(&said)[0]).0, ErrorCode::RadioFault);
    // A radio that ended while a restore waited: the restore is kept.
    let (mut join, clock) = healthy();
    join.station().access(0).unwrap().up = false;
    join.restore(Some(&wanted())).unwrap();
    run(&mut join, &clock, 100);
    join.station().reset = true;
    assert_eq!(join.restore(None), Err(JoinError::RadioFault));
    let mut fresh = FakeStation::new(clock.clone());
    fresh.add(Access::new(b"lab", Security::Wpa2Personal, PASS));
    join.replace_station(fresh);
    assert_eq!(run(&mut join, &clock, 6_000), [JoinEvent::Restored]);
}

/// The stack fails to be read once, just as a recheck looks for regressions.
#[test]
fn a_read_error_fails_the_recheck() {
    let (mut join, clock) = healthy();
    joins(&mut join, &clock);
    join.address().read_errors = 1;
    join.recheck().unwrap();
    let said = run(&mut join, &clock, 1_000);
    assert_eq!(
        rechecks(&said),
        [Err((ErrorCode::Internal, Stage::Address))]
    );
    joins(&mut join, &clock);
}
