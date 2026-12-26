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
    // Reset noticed by the call itself.
    let (mut join, clock) = healthy();
    join.station().reset = true;
    join.begin(&wanted(), Checks::NONE).unwrap();
    let said = run(&mut join, &clock, 100);
    assert_eq!(failed_with(results(&said)[0]).0, ErrorCode::RadioFault);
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
        if f.error == net(NetworkError::AddressTimeout)));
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
    assert_eq!(waits[0], far, "idle");
    assert_eq!(waits[1], Wait::Until(Ticks(15_000_000)), "scan");
    assert!(waits.contains(&Wait::NoWait));
    assert!(waits.contains(&Wait::Until(Ticks(100_000))), "the retry");
    assert!(waits.contains(&Wait::Until(Ticks(15_000_000))), "the stage");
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
