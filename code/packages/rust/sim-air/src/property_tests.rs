//! The numbered properties of RAD01 section 14 that this crate covers, each
//! checked on random cases and checked again with its defect switched on,
//! which must falsify it; and the bounded fuzzing of operation sequences.

use std::panic::RefUnwindSafe;
use std::string::String;
use std::vec;
use std::vec::Vec;

use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;

use crate::clock::DeviceClock;
use crate::draw::{draw, happens};
use crate::flaws::{with_flaws, Flaws};
use crate::port::{FrameRadioPort, RadioEvent};
use crate::power::{beats, linear, sir_db};
use crate::*;

const CASES: usize = 500;
const SEED: u64 = 0x23360;
const PINNED: (usize, u64) = (1012, 8_286_185_421_610_768_819);

/// `prop` holds for every case, and some case shows the defect.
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

fn channel() -> Channel {
    Channel::ieee802154(20).expect("a channel")
}

/// `n` radios on one channel, every pair linked with the same loss.
fn mesh(seed: u64, n: usize, loss_cdb: u16, delay_ns: u32) -> (Air, Vec<DeviceId>) {
    let mut air = Air::new(seed, Limits::default());
    let ids: Vec<DeviceId> = (0..n)
        .map(|_| {
            air.add_device(DeviceSpec::radio(Profile::ieee802154()))
                .expect("room")
        })
        .collect();
    for &a in &ids {
        air.port(a).set_channel(Some(channel())).expect("radio");
        for &b in &ids {
            if a != b {
                let link = Link { loss_cdb, delay_ns };
                air.set_link(a, b, Some(link)).expect("valid");
            }
        }
    }
    (air, ids)
}

/// The frames a device has been handed.
fn frames(air: &mut Air, d: DeviceId) -> Vec<Vec<u8>> {
    let mut got = Vec::new();
    let mut buf = [0u8; 127];
    while let Some(event) = air.port(d).next_event(&mut buf).expect("readable") {
        if let RadioEvent::Received { len, .. } = event {
            got.push(buf[..len].to_vec());
        }
    }
    got
}

fn count(air: &Air, event: TraceEvent) -> usize {
    air.trace().iter().filter(|r| r.event == event).count()
}

/// A lossy exchange that uses many draws: a weak link, a bursty interferer and
/// a chance rule. With `neighbours`, a second pair out of earshot also talks,
/// and its records are left out: the first pair's must not change.
fn noisy_run(seed: u64, neighbours: bool) -> Vec<u8> {
    let mut air = Air::new(seed, Limits::default());
    let spec = DeviceSpec::radio(Profile::ieee802154());
    let a = air.add_device(spec).expect("room");
    let b = air.add_device(spec).expect("room");
    let burst = Pattern::Bursty {
        slot_ns: 100_000,
        on_ppb: 100_000_000,
    };
    let noise = air
        .add_device(DeviceSpec::interferer(channel(), burst, -1_000))
        .expect("room");
    let c = air.add_device(spec).expect("room");
    let d = air.add_device(spec).expect("room");
    let link = Some(Link {
        loss_cdb: 8_000,
        delay_ns: 50,
    });
    for (from, to) in [(a, b), (noise, b), (c, d)] {
        air.set_link(from, to, link).expect("valid");
    }
    for radio in [a, b, c, d] {
        air.port(radio).set_channel(Some(channel())).expect("radio");
    }
    let rule = Rule {
        chance_ppb: 300_000_000,
        optional: true,
        ..Rule::always(Effect::Drop)
    };
    air.add_rule(rule).expect("valid");
    for i in 0..8u8 {
        if neighbours {
            air.port(c).transmit(&[i; 40]).expect("free");
        }
        air.port(a).transmit(&[i; 40]).expect("free");
        air.run_until((u64::from(i) + 1) * 3_000_000).expect("runs");
        let mut buf = [0u8; 127];
        for radio in [a, c] {
            while air
                .port(radio)
                .next_event(&mut buf)
                .expect("readable")
                .is_some()
            {}
        }
    }
    // Transmissions are numbered across the whole air, so that number goes.
    let records: Vec<Record> = air
        .trace()
        .iter()
        .filter(|r| r.device <= noise.0)
        .cloned()
        .map(|mut r| {
            r.sequence = 0;
            r
        })
        .collect();
    encode_trace(0, &records)
}

/// The run of one seed, pinned so that another machine or a later change that
/// alters it is noticed. Taken from this implementation, not computed apart.
#[test]
fn pinned_noisy_run() {
    let bytes = noisy_run(1, false);
    let fnv = bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    assert_eq!((bytes.len(), fnv), PINNED);
}

/// AIR-P1: the same seed and script give the same bytes.
#[test]
fn p1_same_seed_same_trace() {
    holds_and_kills(
        |&c| noisy_run(c, false) == noisy_run(c, false),
        on(|f| f.draws_from_outside_the_run = true),
    );
}

/// AIR-P3: devices that nobody here hears change nothing that is heard here.
#[test]
fn p3_unrelated_devices_change_nothing() {
    holds_and_kills(
        |&c| noisy_run(c, false) == noisy_run(c, true),
        on(|f| f.draws_in_sequence = true),
    );
}

/// AIR-P4: a radio that was sending, or not listening, receives nothing.
#[test]
fn p4_half_duplex_and_listening() {
    holds_and_kills(
        |&c| {
            let (mut air, ids) = mesh(c, 3, 6_000, 10);
            let (a, b, late) = (ids[0], ids[1], ids[2]);
            air.port(late).set_channel(None).expect("radio");
            air.port(a).transmit(&[1; 20]).expect("free");
            air.run_until(c % 700_000).expect("runs");
            // Both of these start after the frame did.
            air.port(b).transmit(&[2; 5]).expect("free");
            air.port(late).set_channel(Some(channel())).expect("radio");
            air.run_until(10_000_000).expect("runs");
            frames(&mut air, b).is_empty() && frames(&mut air, late).iter().all(|f| f[0] != 1)
        },
        on(|f| f.no_half_duplex = true),
    );
}

/// AIR-P5: reception is no earlier than start plus airtime plus delay.
#[test]
fn p5_reception_takes_airtime_and_delay() {
    holds_and_kills(
        |&c| {
            let delay = (c % 10_000) as u32;
            let n = 1 + (c % 127) as usize;
            let (mut air, ids) = mesh(c, 2, 6_000, delay);
            air.port(ids[0]).transmit(&vec![7; n]).expect("free");
            air.run_until(20_000_000).expect("runs");
            let earliest = Profile::ieee802154().airtime.of(n) + u64::from(delay);
            air.trace()
                .iter()
                .filter(|r| r.event == TraceEvent::Rx)
                .all(|r| r.at >= earliest)
                && frames(&mut air, ids[1]).len() == 1
        },
        on(|f| f.delivered_at_start = true),
    );
}

/// AIR-P6: what is received is what was sent, unless the trace says otherwise.
#[test]
fn p6_every_change_is_recorded() {
    holds_and_kills(
        |&c| {
            let (mut air, ids) = mesh(c, 2, 6_000, 10);
            let effect = match c % 3 {
                0 => Effect::FlipBit(c as u32),
                1 => Effect::Truncate((c % 8) as u16),
                _ => Effect::Delay(c % 100),
            };
            air.add_rule(Rule::always(effect)).expect("valid");
            let sent = [0x5a; 16];
            air.port(ids[0]).transmit(&sent).expect("free");
            air.run_until(10_000_000).expect("runs");
            let got = frames(&mut air, ids[1]);
            let named = air
                .trace()
                .iter()
                .any(|r| matches!(r.event, TraceEvent::Fault(_)));
            got.len() == 1 && (got[0] == sent || named)
        },
        on(|f| f.silent_alteration = true),
    );
}

/// AIR-P7: two equal frames that overlap are both lost where both are heard.
#[test]
fn p7_equal_overlapping_frames_collide() {
    holds_and_kills(
        |&c| {
            let (mut air, ids) = mesh(c, 3, 6_000, 10);
            air.port(ids[0]).transmit(&[1; 30]).expect("free");
            air.run_until(c % 900_000).expect("runs");
            air.port(ids[2]).transmit(&[2; 30]).expect("free");
            air.run_until(10_000_000).expect("runs");
            frames(&mut air, ids[1]).is_empty()
                && count(&air, TraceEvent::Lost(Reason::Collision)) == 2
        },
        on(|f| f.first_one_wins = true),
    );
}

/// AIR-P9: nothing crosses a partition, and healing restores delivery.
#[test]
fn p9_partitions() {
    holds_and_kills(
        |&c| {
            let (mut air, ids) = mesh(c, 2, 6_000, 10);
            // The partition starts while the first frame is on the air.
            air.at(1 + c % 500_000, Action::Partition(vec![ids[1]]))
                .expect("valid");
            air.at(5_000_000, Action::Heal).expect("valid");
            air.port(ids[0]).transmit(&[1; 20]).expect("free");
            air.run_until(3_000_000).expect("runs");
            let cut = frames(&mut air, ids[1]).is_empty();
            frames(&mut air, ids[0]);
            // Sent apart, arriving after the heal: still nothing.
            air.run_until(4_999_000).expect("runs");
            air.port(ids[0]).transmit(&[2; 20]).expect("free");
            air.run_until(8_000_000).expect("runs");
            let across = frames(&mut air, ids[1]).is_empty();
            frames(&mut air, ids[0]);
            air.port(ids[0]).transmit(&[3; 20]).expect("free");
            air.run_until(12_000_000).expect("runs");
            cut && across && frames(&mut air, ids[1]) == [vec![3; 20]] && air.finish() == Ok(())
        },
        on(|f| f.partition_at_transmit_only = true),
    );
}

/// AIR-P10: an alarm never fires before the device clock reaches it, at any
/// allowed drift, across jumps and drift changes.
#[test]
fn p10_alarms_are_never_early() {
    holds_and_kills(
        |&c| {
            let mut air = Air::new(c, Limits::default());
            let mut spec = DeviceSpec::radio(Profile::ieee802154());
            spec.drift_ppb = (c % 1_000_001) as i32 - 500_000;
            spec.clock_offset_ns = c % 5_000;
            let d = air.add_device(spec).expect("room");
            let deadline = 10 + c % 1_000_000;
            air.port(d).set_alarm(deadline).expect("room");
            air.at(1_000, Action::Jump(d, c % 3_000)).expect("valid");
            let drift = (c % 999_983) as i32 - 499_991;
            air.at(2_000, Action::Drift(d, drift)).expect("valid");
            while air.step().expect("runs") {}
            let now = air.port(d).now_us().expect("radio");
            let mut buf = [0u8; 1];
            let event = air.port(d).next_event(&mut buf).expect("readable");
            event
                == Some(RadioEvent::Alarm {
                    deadline_us: deadline,
                })
                && now >= deadline
        },
        on(|f| f.timer_rounds_down = true),
    );
}

/// AIR-P11: a refused call changes nothing.
#[test]
fn p11_a_refusal_changes_nothing() {
    holds_and_kills(
        |&c| {
            let limits = Limits {
                history: 1,
                ..Limits::default()
            };
            let mut air = Air::new(c, limits);
            let mut radio = || {
                let d = air
                    .add_device(DeviceSpec::radio(Profile::ieee802154()))
                    .expect("room");
                air.port(d).set_channel(Some(channel())).expect("radio");
                d
            };
            let (a, b) = (radio(), radio());
            air.port(a).transmit(&[1]).expect("first");
            let before = air.trace().to_vec();
            let refused = air.port(b).transmit(&[2; 9]);
            refused == Err(AirError::LimitReached(Limit::History)) && air.trace() == before
        },
        on(|f| f.limit_checked_late = true),
    );
}

/// AIR-P12: a fault that never happened is reported.
#[test]
fn p12_unfired_faults_are_reported() {
    holds_and_kills(
        |&c| {
            let (mut air, ids) = mesh(c, 2, 6_000, 10);
            let skip = 1 + (c % 5) as u32;
            let rule = Rule {
                skip,
                ..Rule::always(Effect::Drop)
            };
            air.add_rule(rule).expect("valid");
            air.port(ids[0]).transmit(&[1]).expect("free");
            air.run_until(1_000_000).expect("runs");
            air.unfired() == 1 && air.finish() == Err(AirError::Unfired { count: 1 })
        },
        on(|f| f.forgets_unfired = true),
    );
}

/// AIR-P13: every transmission has one outcome at every radio in range.
#[test]
fn p13_every_transmission_is_accounted_for() {
    holds_and_kills(
        |&c| {
            let n = 3 + (c % 4) as usize;
            let loss = 9_000 + (c % 2_000) as u16;
            let (mut air, ids) = mesh(c, n, loss, 10);
            air.port(ids[0]).transmit(&[9; 50]).expect("free");
            air.run_until(10_000_000).expect("runs");
            let outcomes = air
                .trace()
                .iter()
                .filter(|r| matches!(r.event, TraceEvent::Rx | TraceEvent::Lost(_)))
                .count();
            // In range: above the noise.
            let in_range = if -i32::from(loss) > -11_000 { n - 1 } else { 0 };
            outcomes == in_range
        },
        on(|f| f.loss_without_record = true),
    );
}

/// AIR-P14: a device's clock never goes back.
#[test]
fn p14_local_time_never_decreases() {
    holds_and_kills(
        |&c| {
            let mut r = SplitMix64::new(c);
            let mut clock = DeviceClock::new(r.next_u64() % 1_000, 500_000);
            let (mut t, mut last) = (0u64, 0u64);
            (0..20).all(|_| {
                t += r.next_u64() % 10_000_000;
                let drift = (r.next_u64() % 1_000_001) as i32 - 500_000;
                let before = clock.local(t);
                clock.change(t, r.next_u64() % 100, Some(drift));
                let ok = before >= last && clock.local(t) >= before;
                last = clock.local(t);
                ok
            })
        },
        on(|f| f.clock_recomputed = true),
    );
}

/// AIR-P15: the order at one instant does not depend on anything but the key:
/// with no delay, the sender learns its frame is done before the receiver is
/// handed it, and both happen at the same instant.
#[test]
fn p15_end_of_transmission_comes_first() {
    holds_and_kills(
        |&c| {
            let (mut air, ids) = mesh(c, 2, 6_000, 0);
            air.port(ids[0]).transmit(&[1]).expect("free");
            air.step().expect("runs");
            let mut buf = [0u8; 4];
            let first = air.port(ids[0]).next_event(&mut buf).expect("readable");
            matches!(first, Some(RadioEvent::TxDone { .. })) && count(&air, TraceEvent::Rx) == 0
        },
        on(|f| f.end_after_arrivals = true),
    );
}

const GOLDEN_DRAWS: [u64; 3] = [0x3fe375d6162c14ce, 0xcbd37ad29b93b094, 0xcfe699ecd0f56c65];

/// AIR-P16: golden values, computed apart from this crate (Python, from
/// RAD01's pseudocode and formulas).
#[test]
fn p16_golden_draws() {
    holds_and_kills(
        |_| {
            draw(1, [1, 2, 3, 4, 5]) == GOLDEN_DRAWS[0]
                && draw(0, [0; 5]) == GOLDEN_DRAWS[1]
                && draw(u64::MAX, [u64::MAX; 5]) == GOLDEN_DRAWS[2]
        },
        on(|f| f.words_mixed_backwards = true),
    );
}

/// AIR-P16: half-open intervals, so back-to-back frames do not collide.
#[test]
fn p16_back_to_back_frames_do_not_collide() {
    holds_and_kills(
        |&c| {
            let (mut air, ids) = mesh(c, 3, 6_000, 0);
            let n = 1 + (c % 60) as usize;
            air.port(ids[0]).transmit(&vec![1; n]).expect("free");
            air.run_until(Profile::ieee802154().airtime.of(n))
                .expect("runs");
            air.port(ids[2]).transmit(&vec![2; n]).expect("free");
            air.run_until(20_000_000).expect("runs");
            // The middle radio hears both.
            frames(&mut air, ids[1]).len() == 2
        },
        on(|f| f.closed_intervals = true),
    );
}

/// AIR-P17: once a rule ends, the link behaves again.
#[test]
fn p17_faults_end() {
    holds_and_kills(
        |&c| {
            let (mut air, ids) = mesh(c, 2, 6_000, 10);
            let until = match c % 2 {
                0 => Until::Cleared,
                _ => Until::At(1_000_000),
            };
            let rule = Rule {
                until,
                ..Rule::always(Effect::Drop)
            };
            let rule = air.add_rule(rule).expect("valid");
            air.port(ids[0]).transmit(&[1]).expect("free");
            air.run_until(1_000_000).expect("runs");
            let dropped = frames(&mut air, ids[1]).is_empty();
            frames(&mut air, ids[0]);
            if until == Until::Cleared {
                air.clear(rule).expect("known");
            }
            air.port(ids[0]).transmit(&[2]).expect("free");
            air.run_until(2_000_000).expect("runs");
            dropped && frames(&mut air, ids[1]) == [vec![2]]
        },
        on(|f| f.clear_ignored = true),
    );
}

/// Golden values of the power table and airtimes.
#[test]
fn golden_power_and_airtime() {
    assert_eq!(linear(-21_000), 1);
    assert_eq!(linear(0), 1_000_000_000_000_000_000_000);
    assert_eq!(linear(-30_000), 0);
    assert_eq!(linear(9_999), linear(5_000));
    // 3 dB is a factor of 1.995262314968880 (10^0.3).
    assert_eq!(linear(-8_700), 1_995_262_315_000);
    assert!(beats(linear(-6_000), linear(-6_300), 300));
    assert!(!beats(linear(-6_000), linear(-6_299), 300));
    assert!(!beats(1, u128::MAX, 3_000));
    assert_eq!(sir_db(linear(-6_000), linear(-7_000)), 10);
    assert_eq!(sir_db(1, 2), 0);
    assert_eq!(Profile::ieee802154().airtime.of(127), 133 * 32_000);
    assert_eq!(Profile::ble_1m().airtime.of(37), 376_000);
    assert_eq!(Profile::ble_2m().airtime.of(37), 192_000);
    // 100 bytes at 6 Mbit/s on 2.4 GHz: 20 + 4 * ceil(822 / 24) + 6 us.
    assert_eq!(Profile::wifi_ofdm(24, true).airtime.of(100), 166_000);
    assert_eq!(Profile::wifi_ofdm(24, false).airtime.of(100), 160_000);
    assert_eq!(Profile::wifi_ofdm(24, false).airtime.byte_start(3), 26_666);
    assert!(happens(0, 1));
    assert!(!happens(u64::MAX, 999_999_999));
}

/// One byte-decoded operation on the air.
fn operate(air: &mut Air, r: &mut SplitMix64) {
    let d = DeviceId((r.next_u64() % 6) as u16);
    let e = DeviceId((r.next_u64() % 6) as u16);
    let tune = match r.next_u64() % 5 {
        0 => None,
        1 => Channel::ieee802154(21),
        _ => Some(channel()),
    };
    let small = r.next_u64() % 2_000_000;
    let effect = match r.next_u64() % 6 {
        0 => Effect::Drop,
        1 => Effect::Delay(small),
        2 => Effect::Copies((r.next_u64() % 4) as u8 + 1),
        3 => Effect::Reorder {
            after: (r.next_u64() % 3) as u8,
            deadline_ns: small,
        },
        4 => Effect::FlipBit(r.next_u64() as u32),
        _ => Effect::Truncate((r.next_u64() % 9) as u16),
    };
    let link = (!r.next_u64().is_multiple_of(5)).then(|| Link {
        loss_cdb: (r.next_u64() % 11_000) as u16,
        delay_ns: (r.next_u64() % 2_000) as u32,
    });
    let when = air.now() + small;
    let _ = match r.next_u64() % 16 {
        0..=3 => {
            let len = (r.next_u64() % 130) as usize;
            let byte = r.next_u64() as u8;
            air.port(d).transmit(&vec![byte; len]).map(|_| ())
        }
        4 => air.port(d).set_channel(tune),
        5 => air.set_link(d, e, link),
        6 => {
            let rule = Rule {
                from: r.next_u64().is_multiple_of(2).then_some(d),
                skip: (r.next_u64() % 3) as u32,
                chance_ppb: (r.next_u64() % 1_100_000_000) as u32,
                optional: true,
                ..Rule::always(effect)
            };
            air.add_rule(rule).map(|_| ())
        }
        7 => air.clear(RuleId((r.next_u64() % 4) as usize)),
        8 => {
            let action = match r.next_u64() % 7 {
                0 => Action::Partition(vec![d]),
                1 => Action::Heal,
                2 => Action::Clear(RuleId(0)),
                3 => Action::SetLink(d, e, link),
                4 => Action::Listen(d, tune),
                5 => Action::Jump(d, small),
                _ => Action::Drift(d, (small % 1_200_000) as i32 - 600_000),
            };
            air.at(when, action)
        }
        9 => {
            let local = air.port(d).now_us().unwrap_or(0);
            air.port(d).set_alarm(local + small / 1_000)
        }
        10 => air.port(d).channel_clear().map(|_| ()),
        11..=13 => {
            let mut buf = vec![0u8; (r.next_u64() % 140) as usize];
            air.port(d).next_event(&mut buf).map(|_| ())
        }
        _ => air.run_until(when),
    };
}

/// A small air with every kind of device.
fn crowded(seed: u64, limits: Limits, accepts_bad_fcs: bool) -> Air {
    let mut air = Air::new(seed, limits);
    let mut spec = DeviceSpec::radio(Profile::ieee802154());
    spec.accepts_bad_fcs = accepts_bad_fcs;
    for _ in 0..3 {
        let _ = air.add_device(spec);
    }
    let _ = air.add_device(DeviceSpec::radio(Profile::wifi_ofdm(24, true)));
    let periodic = Pattern::Periodic {
        on_ns: 50_000,
        period_ns: 700_000,
    };
    let _ = air.add_device(DeviceSpec::interferer(channel(), periodic, -3_000));
    let bursty = Pattern::Bursty {
        slot_ns: 250_000,
        on_ppb: 300_000_000,
    };
    let wide = Channel::wifi_2ghz(9).expect("a channel");
    let _ = air.add_device(DeviceSpec::interferer(wide, bursty, -2_000));
    for a in 0..6 {
        for b in 0..6 {
            let link = Link {
                loss_cdb: 7_000 + 100 * (a * 7 + b),
                delay_ns: 20,
            };
            let _ = air.set_link(DeviceId(a), DeviceId(b), Some(link));
        }
        let _ = air.port(DeviceId(a)).set_channel(Some(channel()));
    }
    air
}

/// Bounded, seeded fuzzing of operation sequences: nothing panics, time only
/// increases, and two runs of one sequence give one trace.
#[test]
fn fuzz_operation_sequences() {
    let mut operations = 0u32;
    for case in 0..400u64 {
        let limits = match case % 4 {
            0 => Limits {
                pending_events: 6,
                history: 3,
                script: 3,
                queue: 1,
                ..Limits::default()
            },
            1 => Limits {
                trace_records: 5 + (case % 40) as usize,
                budget: 30,
                rounds: 1,
                ..Limits::default()
            },
            2 => Limits {
                devices: 4,
                trace_bytes: 400,
                ..Limits::default()
            },
            _ => Limits::default(),
        };
        let run = || {
            let mut air = crowded(case, limits, case % 8 < 4);
            let mut r = SplitMix64::new(case ^ 0xA1B);
            let mut last = 0;
            for _ in 0..100 {
                operate(&mut air, &mut r);
                assert!(air.now() >= last, "time went back, case {case}");
                last = air.now();
            }
            let _ = air.finish();
            encode_trace(air.seed(), air.trace())
        };
        assert_eq!(run(), run(), "case {case}");
        operations += 100;
    }
    assert!(operations >= 10_000);
}
