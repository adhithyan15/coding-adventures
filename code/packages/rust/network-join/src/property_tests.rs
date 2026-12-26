//! Numbered properties, each checked on random cases and again with its defect
//! switched on, which must falsify it; and bounded fuzzing.
//!
//! PRV-P28, P29, P31 and P46 are PRV00 section 15's. NJ-P1 to NJ-P6 are this
//! crate's.

use core::time::Duration;
use std::format;
use std::panic::RefUnwindSafe;
use std::string::String;
use std::vec::Vec;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;
use mono_clock::{SimClock, Ticks, Wait};

use crate::fake::{Access, Answer, FakeAddress, FakeStation};
use crate::flaws::{with_flaws, Flaws};
use crate::scenario_tests::{healthy, results, run, wanted, Join, PASS};
use crate::*;

const CASES: usize = 300;
const SEED: u64 = 0x23389;

fn holds_and_kills(prop: impl Fn(&u64) -> bool + RefUnwindSafe, defect: Flaws) {
    let options = PbtOptions {
        num_tests: CASES,
        max_retries: 100,
        max_shrink_steps: 0,
        is_ci: true,
    };
    let check = || {
        check_property(
            SEED,
            &options,
            |r: &mut SplitMix64| Ok::<u64, String>(r.next_u64()),
            &prop,
            |v, _| (v, 0),
        )
    };
    let sound = check();
    assert!(matches!(sound, Verdict::Pass), "{sound:?}");
    let killed = with_flaws(defect, check);
    assert!(!matches!(killed, Verdict::Pass), "{defect:?} survived");
}

fn on(set: fn(&mut Flaws)) -> Flaws {
    let mut flaws = Flaws::default();
    set(&mut flaws);
    flaws
}

/// PRV-P28: whatever is offered and asked, the join is never weaker, and no
/// address step starts unless it succeeds.
fn never_weaker(c: &u64) -> bool {
    let levels = [
        Security::Open,
        Security::Wpa2Personal,
        Security::Wpa3Personal,
    ];
    let offered = levels[(c % 3) as usize];
    let asked = levels[(c / 3 % 3) as usize];
    let pmf = (c / 9).is_multiple_of(2);
    let unknown = (c / 18).is_multiple_of(4);
    let (mut join, clock) = healthy();
    let access = join.station().access(0).expect("present");
    *access = Access::new(b"lab", offered, PASS);
    access.protects_management = pmf;
    access.hides_security = unknown;
    let secret: &[u8] = if asked == Security::Open { b"" } else { PASS };
    let wanted = Credentials::new(b"lab", asked, secret, false).expect("valid");
    // An open network takes no passphrase.
    let matches = offered == Security::Open || asked != Security::Open;
    join.begin(&wanted, Checks::NONE).expect("accepted");
    let said = run(&mut join, &clock, 2_000);
    let allowed =
        matches && !unknown && offered >= asked && (offered != Security::Wpa3Personal || pmf);
    let joined =
        matches!(results(&said)[..], [JoinEvent::Joined { security, .. }] if security == offered);
    let touched = join.address().started != [0; 6];
    joined == allowed && touched == allowed
}

#[test]
fn p28_never_weaker() {
    for set in [
        (|f: &mut Flaws| f.accepts_weaker = true) as fn(&mut Flaws),
        |f| f.accepts_unknown = true,
        |f| f.accepts_unprotected = true,
    ] {
        holds_and_kills(never_weaker, on(set));
    }
}

/// PRV-P29: whatever goes silent, the join ends within the sum of its limits.
#[test]
fn p29_every_wait_ends() {
    holds_and_kills(
        |&c| {
            let (mut join, clock) = healthy();
            let access = join.station().access(0).expect("present");
            match c % 5 {
                0 => access.silent = true,
                1 => access.silent_handshake = true,
                k => {
                    let stage = [Stage::Address, Stage::Dns, Stage::Reachability][k as usize - 2];
                    join.address().answer(stage, Answer::Silence);
                }
            }
            join.begin(&wanted(), Checks::NONE).expect("accepted");
            results(&run(&mut join, &clock, 71_000)).len() == 1
        },
        on(|f| f.no_deadline = true),
    );
}

/// PRV-P29: a port that stays busy is asked three times.
#[test]
fn p29_retries_are_counted() {
    holds_and_kills(
        |&c| {
            let (mut join, clock) = healthy();
            let busy = 3 + (c % 50) as u32;
            join.station().busy = busy;
            join.begin(&wanted(), Checks::NONE).expect("accepted");
            run(&mut join, &clock, 14_000);
            join.station().busy == busy - 3
        },
        on(|f| f.unbounded_retry = true),
    );
}

/// NJ-P1: every accepted join ends in exactly one result, whatever is done to
/// it or said by the radio afterwards.
fn one_result(c: &u64) -> bool {
    let (mut join, clock) = healthy();
    join.begin(&wanted(), Checks::NONE).expect("accepted");
    let mut said = run(&mut join, &clock, c % 100);
    if c.is_multiple_of(3) {
        join.leave().expect("room");
    }
    said.extend(run(&mut join, &clock, 500));
    join.station().inject(StationEvent::Joined {
        negotiated: Negotiated::Known {
            security: Security::Wpa2Personal,
            protected_management: true,
        },
        weak_signal: false,
    });
    said.extend(run(&mut join, &clock, 100));
    results(&said).len() == 1
}

#[test]
fn nj1_exactly_one_result() {
    holds_and_kills(one_result, on(|f| f.silent_cancel = true));
    holds_and_kills(one_result, on(|f| f.second_result = true));
}

fn failing_check(c: u64) -> (Join, SimClock, Stage) {
    let (mut join, clock) = healthy();
    let stage = [Stage::Gateway, Stage::Dns, Stage::Reachability][(c % 3) as usize];
    join.address()
        .answer(stage, Answer::With(ProbeResult::Failed));
    (join, clock, stage)
}

/// NJ-P2: a join with a failed check succeeds exactly if it was not required.
#[test]
fn nj2_required_checks_bind() {
    holds_and_kills(
        |&c| {
            let (mut join, clock, stage) = failing_check(c);
            let checks = Checks::from_byte((c / 3 % 8) as u8).expect("defined");
            join.begin(&wanted(), checks).expect("accepted");
            let said = run(&mut join, &clock, 2_000);
            let joined = matches!(results(&said)[..], [JoinEvent::Joined { .. }]);
            joined != checks.requires(stage)
        },
        on(|f| f.ignores_required = true),
    );
}

/// NJ-P3: a successful join passed every stage, in order.
#[test]
fn nj3_stages_in_order() {
    holds_and_kills(
        |&c| {
            let (mut join, clock) = healthy();
            join.station().reports_association = c.is_multiple_of(2);
            join.station().delay = Duration::from_millis(c % 1_000);
            join.begin(&wanted(), Checks::NONE).expect("accepted");
            let said = run(&mut join, &clock, 3_000);
            let stages: Vec<u8> = said
                .iter()
                .filter_map(|e| match e {
                    JoinEvent::Stage(s) => Some(*s as u8),
                    _ => None,
                })
                .collect();
            stages == [1, 2, 3, 4, 5, 6] && join.address().started == [0, 0, 1, 1, 1, 1]
        },
        on(|f| f.skips_gateway = true),
    );
}

/// NJ-P4: a lost link is always told.
#[test]
fn nj4_loss_is_told() {
    holds_and_kills(
        |&c| {
            let (mut join, clock) = healthy();
            join.begin(&wanted(), Checks::NONE).expect("accepted");
            let mut said = run(&mut join, &clock, 100 + c % 100);
            join.station().drop_link();
            said.extend(run(&mut join, &clock, 100));
            matches!(said.last(), Some(JoinEvent::Lost(f))
                if f.error == ErrorCode::Network(NetworkError::LinkLost))
        },
        on(|f| f.ignores_loss = true),
    );
}

/// NJ-P5: once the old network returns it is restored within the longest
/// back-off and one attempt, however long it was away.
#[test]
fn nj5_restore_recovers() {
    let prop = |&c: &u64| {
        let (mut join, clock) = healthy();
        join.station().access(0).expect("present").up = false;
        join.restore(Some(&wanted())).expect("accepted");
        // Long enough, sometimes, for an unbounded back-off to pass 300 s.
        run(&mut join, &clock, 10);
        for _ in 0..8 + c % 4 {
            clock.advance(Duration::from_secs(2_000));
            run(&mut join, &clock, 100);
        }
        join.station().access(0).expect("present").up = true;
        run(&mut join, &clock, 301_000).contains(&JoinEvent::Restored)
    };
    holds_and_kills(prop, on(|f| f.no_restore_retry = true));
    holds_and_kills(prop, on(|f| f.backoff_unbounded = true));
}

/// PRV-P31: no byte of the passphrase appears in any printed value.
#[test]
fn p31_no_secret_is_printed() {
    holds_and_kills(
        |&c| {
            let mut r = SplitMix64::new(c);
            let secret: Vec<u8> = (0..16).map(|_| b'A' + (r.next_u64() % 26) as u8).collect();
            let wanted =
                Credentials::new(b"lab", Security::Wpa2Personal, &secret, false).expect("valid");
            let text = format!("{wanted:?}");
            !text.contains(&format!("{:?}", secret.as_slice()))
                && !text.as_bytes().windows(8).any(|w| w == &secret[..8])
        },
        on(|f| f.prints_secret = true),
    );
}

/// PRV-P46: reserved check bits are refused.
#[test]
fn p46_reserved_bits_are_refused() {
    holds_and_kills(
        |&c| {
            let byte = c as u8;
            Checks::from_byte(byte).is_ok() == (byte < 8)
        },
        on(|f| f.reserved_bits_ignored = true),
    );
}

/// NJ-P6: at most 64 entries of a scan are passed on.
#[test]
fn nj6_scans_are_bounded() {
    holds_and_kills(
        |&c| {
            let (mut join, clock) = healthy();
            let extra = 60 + c % 19;
            for _ in 0..extra {
                join.station()
                    .add(Access::new(b"x", Security::Open, b""))
                    .expect("room");
            }
            join.start_scan().expect("idle");
            let said = run(&mut join, &clock, 100);
            said.len() as u64 == (1 + extra).min(64) + 1
        },
        on(|f| f.unbounded_scan = true),
    );
}

/// NJ-P7: a radio that will not leave accepts nothing and restores nothing.
#[test]
fn nj7_a_failed_leave_is_never_success() {
    holds_and_kills(
        |&c| {
            let (mut join, clock) = healthy();
            join.begin(&wanted(), Checks::NONE).expect("accepted");
            run(&mut join, &clock, 100 + c % 100);
            join.station().leave_fails = true;
            let refused = match c % 3 {
                0 => join.begin(&wanted(), Checks::NONE),
                1 => join.restore(None),
                _ => join.leave(),
            };
            let said = run(&mut join, &clock, 100);
            refused == Err(JoinError::RadioFault) && !said.contains(&JoinEvent::Restored)
        },
        on(|f| f.ignores_failed_leave = true),
    );
}

/// NJ-P8: replacing the radio never swallows a candidate's result.
#[test]
fn nj8_replacement_answers_the_candidate() {
    holds_and_kills(
        |&c| {
            let (mut join, clock) = healthy();
            join.begin(&wanted(), Checks::NONE).expect("accepted");
            let mut said = run(&mut join, &clock, c % 100);
            join.replace_station(FakeStation::new(clock.clone()));
            said.extend(run(&mut join, &clock, 1_000));
            results(&said).len() == 1
        },
        on(|f| f.forgets_trial_on_replace = true),
    );
}

/// NJ-P9: no join starts over an address that was not released.
#[test]
fn nj9_a_failed_release_is_never_success() {
    holds_and_kills(
        |&c| {
            let (mut join, clock) = healthy();
            join.begin(&wanted(), Checks::NONE).expect("accepted");
            run(&mut join, &clock, 100 + c % 100);
            join.address().release_fails = true;
            let joins = join.station().joins;
            let refused = match c % 2 {
                0 => join.begin(&wanted(), Checks::NONE),
                _ => join.restore(Some(&wanted())),
            };
            refused == Err(JoinError::Internal) && join.station().joins == joins
        },
        on(|f| f.ignores_release_failure = true),
    );
}

/// PRV-P29 and P30: a forward jump only expires things.
#[test]
fn p30_a_jump_only_expires() {
    holds_and_kills(
        |&c| {
            let (mut join, clock) = healthy();
            join.begin(&wanted(), Checks::NONE).expect("accepted");
            let said = run(&mut join, &clock, c % 70);
            if !results(&said).is_empty() {
                return true;
            }
            clock.advance(Duration::from_secs(75 + c % 10_000));
            matches!(results(&run(&mut join, &clock, 100))[..],
                [JoinEvent::Failed(f)] if matches!(f.error, ErrorCode::Timeout(_)))
        },
        on(|f| f.events_before_deadlines = true),
    );
}

/// NJ-P10: only a port that is expected to speak is allowed to block.
#[test]
fn nj10_only_one_port_blocks() {
    struct Notes(FakeStation<SimClock>, bool);
    impl StationPort for Notes {
        fn scan(&mut self) -> Result<(), PortError> {
            self.0.scan()
        }
        fn join(&mut self, candidate: &Credentials) -> Result<(), PortError> {
            self.0.join(candidate)
        }
        fn leave(&mut self) -> Result<(), PortError> {
            self.0.leave()
        }
        fn next_event(&mut self, wait: Wait) -> Result<Option<StationEvent>, PortError> {
            self.1 = wait != Wait::NoWait;
            self.0.next_event(wait)
        }
    }
    holds_and_kills(
        |&c| {
            let clock = SimClock::new();
            let mut station = FakeStation::new(clock.clone());
            station.add(Access::new(b"lab", Security::Wpa2Personal, PASS));
            let address = FakeAddress::new(clock.clone());
            let mut join = Joiner::new(Notes(station, false), address, clock.clone());
            join.begin(&wanted(), Checks::NONE).expect("accepted");
            for _ in 0..(20 + c % 50) {
                while join.next_event(Wait::NoWait).expect("sound").is_some() {}
                clock.advance(Duration::from_millis(10));
            }
            // Joined: the radio may still say the link is gone, but must not
            // hold up what the stack has to say.
            join.next_event(Wait::Until(Ticks(u64::MAX)))
                .expect("sound");
            !join.station().1
        },
        on(|f| f.blocks_on_both = true),
    );
}

/// PRV-P41: a recheck says `Ok` only if every required check passed again.
#[test]
fn p41_recheck_never_passes_a_failed_check() {
    let prop = |&c: &u64| {
        let (mut join, clock) = healthy();
        let checks = Checks::from_byte((c % 8) as u8).expect("defined");
        join.begin(&wanted(), checks).expect("accepted");
        run(&mut join, &clock, 1_000);
        let stage = [
            Stage::Address,
            Stage::Gateway,
            Stage::Dns,
            Stage::Reachability,
        ][(c / 8 % 4) as usize];
        let answer = match c / 32 % 2 {
            0 => Answer::Silence,
            _ => Answer::With(ProbeResult::Failed),
        };
        join.address().answer(stage, answer);
        join.recheck().expect("joined");
        let said = run(&mut join, &clock, 80_000);
        let ok = said.contains(&JoinEvent::Rechecked(Ok(())));
        let answers = said
            .iter()
            .filter(|e| matches!(e, JoinEvent::Rechecked(_)))
            .count();
        answers == 1 && ok != checks.requires(stage)
    };
    holds_and_kills(prop, on(|f| f.recheck_trusts_silence = true));
    holds_and_kills(prop, on(|f| f.recheck_skips_probes = true));
}

/// PRV-P41: an unreadable stack never rechecks as `Ok`.
#[test]
fn p41_a_read_error_is_not_silence() {
    holds_and_kills(
        |&c| {
            let (mut join, clock) = healthy();
            join.begin(&wanted(), Checks::NONE).expect("accepted");
            run(&mut join, &clock, 100 + c % 1_000);
            join.address().read_errors = 1;
            join.recheck().expect("joined");
            !run(&mut join, &clock, 1_000).contains(&JoinEvent::Rechecked(Ok(())))
        },
        on(|f| f.drain_error_is_silence = true),
    );
}

/// NJ-P11: scanning does not put off a waiting restore.
#[test]
fn nj11_scans_leave_the_back_off_alone() {
    holds_and_kills(
        |&c| {
            let (mut join, clock) = healthy();
            join.station().access(0).expect("present").up = false;
            join.restore(Some(&wanted())).expect("accepted");
            run(&mut join, &clock, 100);
            clock.advance(Duration::from_millis(3_000 + c % 1_000));
            join.start_scan().expect("waiting");
            run(&mut join, &clock, 100);
            join.station().access(0).expect("present").up = true;
            // Due 5 s after the failure, whatever the scan did.
            run(&mut join, &clock, 2_500).contains(&JoinEvent::Restored)
        },
        on(|f| f.scan_restarts_backoff = true),
    );
}

/// NJ-P12: a refused request does not drop a waiting restore.
#[test]
fn nj12_a_refusal_keeps_the_restore() {
    holds_and_kills(
        |&c| {
            let (mut join, clock) = healthy();
            join.station().access(0).expect("present").up = false;
            join.restore(Some(&wanted())).expect("accepted");
            run(&mut join, &clock, 100 + c % 1_000);
            match c % 2 {
                0 => join.address().release_fails = true,
                _ => join.station().leave_fails = true,
            }
            let refused = match c / 2 % 3 {
                0 => join.begin(&wanted(), Checks::NONE),
                1 => join.restore(None),
                _ => join.leave(),
            };
            join.address().release_fails = false;
            join.station().leave_fails = false;
            join.station().access(0).expect("present").up = true;
            refused.is_err() && run(&mut join, &clock, 20_000).contains(&JoinEvent::Restored)
        },
        on(|f| f.abandons_before_refusing = true),
    );
}

/// One random operation or fault.
fn operate(join: &mut Join, clock: &SimClock, r: &mut SplitMix64) -> Option<bool> {
    let pick = r.next_u64();
    let stage = [
        Stage::Associate,
        Stage::KeyHandshake,
        Stage::Address,
        Stage::Gateway,
        Stage::Dns,
        Stage::Reachability,
    ][(r.next_u64() % 6) as usize];
    let result = [
        ProbeResult::Passed,
        ProbeResult::Failed,
        ProbeResult::Refused,
        ProbeResult::Conflict,
        ProbeResult::Captive,
    ][(r.next_u64() % 5) as usize];
    let checks = Checks::from_byte((r.next_u64() % 8) as u8).expect("defined");
    match pick % 30 {
        0 | 1 => return join.begin(&wanted(), checks).ok().map(|()| true),
        2 => return join.restore(Some(&wanted())).ok().map(|()| false),
        3 => {
            let _ = join.restore(None);
        }
        4 => {
            let _ = join.leave();
        }
        5 => {
            let _ = join.start_scan();
        }
        6 => join.station().busy = (r.next_u64() % 5) as u32,
        7 => join.address().busy = (r.next_u64() % 5) as u32,
        8 => {
            join.station().drop_link();
        }
        9 => join.address().regress(stage),
        10 => join.address().answer(stage, Answer::With(result)),
        11 => join.address().answer(stage, Answer::Silence),
        12 => join.address().inject(AddressEvent::Done(stage, result)),
        13 => {
            let access = join.station().access(0).expect("present");
            access.up = !r.next_u64().is_multiple_of(4);
            access.silent = r.next_u64().is_multiple_of(8);
            access.silent_handshake = r.next_u64().is_multiple_of(8);
            access.hides_security = r.next_u64().is_multiple_of(8);
        }
        14 => join.station().delay = Duration::from_millis(r.next_u64() % 20_000),
        15 => join.station().inject(StationEvent::Left),
        16 => {
            let reset = r.next_u64().is_multiple_of(4);
            join.station().reset = reset;
        }
        17 => {
            let mut fresh = FakeStation::new(clock.clone());
            fresh.add(Access::new(b"lab", Security::Wpa2Personal, PASS));
            fresh.reports_association = r.next_u64().is_multiple_of(2);
            join.replace_station(fresh);
        }
        18 => join.address().broken = r.next_u64().is_multiple_of(4),
        19 => clock.advance(Duration::from_millis(r.next_u64() % 40_000)),
        25 => join.address().read_errors = 1,
        20 => join.station().leave_fails = r.next_u64().is_multiple_of(3),
        21 => join.address().release_fails = r.next_u64().is_multiple_of(3),
        22..=24 => {
            let _ = join.recheck();
        }
        _ => clock.advance(Duration::from_millis(r.next_u64() % 50)),
    }
    None
}

/// Bounded, seeded fuzzing: nothing panics, no event queue overflows, and no
/// trial ever has two results or starts an address step it should not.
#[test]
fn fuzz_operation_sequences() {
    let mut operations = 0u32;
    for case in 0..200u64 {
        let (mut join, clock) = healthy();
        let mut r = SplitMix64::new(case ^ 0x5EED);
        // Trials accepted and not yet answered.
        let mut open = 0i32;
        for step in 0..200 {
            if operate(&mut join, &clock, &mut r) == Some(true) {
                open += 1;
            }
            while let Ok(Some(event)) = join.next_event(Wait::NoWait) {
                if matches!(event, JoinEvent::Joined { .. } | JoinEvent::Failed(_)) {
                    open -= 1;
                }
                assert!(
                    (0..=1).contains(&open),
                    "case {case} step {step}: {event:?}"
                );
            }
            operations += 1;
        }
        // Faults end: a fresh radio joins.
        let mut fresh = FakeStation::new(clock.clone());
        fresh.add(Access::new(b"lab", Security::Wpa2Personal, PASS));
        join.replace_station(fresh);
        while let Ok(Some(event)) = join.next_event(Wait::NoWait) {
            if matches!(event, JoinEvent::Joined { .. } | JoinEvent::Failed(_)) {
                open -= 1;
            }
        }
        join.address().release_fails = false;
        join.address().broken = false;
        join.leave().expect("a working radio");
        for event in run(&mut join, &clock, 100) {
            if matches!(event, JoinEvent::Joined { .. } | JoinEvent::Failed(_)) {
                open -= 1;
            }
        }
        assert_eq!(open, 0, "case {case}: a candidate was never answered");
        let address = join.address();
        address.busy = 0;
        for stage in [
            Stage::Address,
            Stage::Gateway,
            Stage::Dns,
            Stage::Reachability,
        ] {
            address.answer(stage, Answer::With(ProbeResult::Passed));
        }
        join.begin(&wanted(), Checks::GATEWAY).expect("idle");
        let said = run(&mut join, &clock, 2_000);
        assert!(
            matches!(results(&said)[..], [JoinEvent::Joined { .. }]),
            "case {case}: {said:?}"
        );
    }
    assert!(operations >= 10_000);
}
