//! The fault matrix: for each kind of fault, inject it, assert what the
//! devices see, clear it and assert that they recover. And the refusals and
//! bounds.

use std::format;
use std::vec;
use std::vec::Vec;

use crate::port::{FrameRadioPort, RadioEvent};
use crate::*;

fn channel() -> Channel {
    Channel::ieee802154(15).expect("a channel")
}

/// Two radios, linked both ways and listening.
fn pair(limits: Limits) -> (Air, DeviceId, DeviceId) {
    let mut air = Air::new(5, limits);
    let spec = DeviceSpec::radio(Profile::ieee802154());
    let a = air.add_device(spec).expect("room");
    let b = air.add_device(spec).expect("room");
    let link = Link {
        loss_cdb: 6_000,
        delay_ns: 100,
    };
    air.set_link(a, b, Some(link)).expect("valid");
    air.set_link(b, a, Some(link)).expect("valid");
    for d in [a, b] {
        air.port(d).set_channel(Some(channel())).expect("radio");
    }
    (air, a, b)
}

fn events(air: &mut Air, d: DeviceId) -> Vec<(RadioEvent, Vec<u8>)> {
    let mut got = Vec::new();
    let mut buf = [0u8; 127];
    while let Some(event) = air.port(d).next_event(&mut buf).expect("readable") {
        let bytes = match event {
            RadioEvent::Received { len, .. } => buf[..len].to_vec(),
            _ => Vec::new(),
        };
        got.push((event, bytes));
    }
    got
}

fn frames(air: &mut Air, d: DeviceId) -> Vec<Vec<u8>> {
    events(air, d)
        .into_iter()
        .filter(|(e, _)| matches!(e, RadioEvent::Received { .. }))
        .map(|(_, bytes)| bytes)
        .collect()
}

/// Send from `a`, run two milliseconds and collect what `b` got.
fn send(air: &mut Air, a: DeviceId, b: DeviceId, frame: &[u8]) -> Vec<Vec<u8>> {
    events(air, a);
    air.port(a).transmit(frame).expect("free");
    let later = air.now() + 6_000_000;
    air.run_until(later).expect("runs");
    frames(air, b)
}

fn lost(air: &Air, reason: Reason) -> bool {
    air.trace()
        .iter()
        .any(|r| r.event == TraceEvent::Lost(reason))
}

/// Inject `effect`, look at what arrives, clear it, and see a clean frame.
fn inject(effect: Effect) -> (Vec<Vec<u8>>, Air) {
    let (mut air, a, b) = pair(Limits::default());
    let rule = Rule {
        until: Until::Cleared,
        ..Rule::always(effect)
    };
    let rule = air.add_rule(rule).expect("valid");
    let during = send(&mut air, a, b, &[0x11; 8]);
    air.at(air.now(), Action::Clear(rule)).expect("valid");
    assert_eq!(
        send(&mut air, a, b, &[0x22; 8]),
        [vec![0x22; 8]],
        "recovery"
    );
    assert_eq!(air.finish(), Ok(()));
    (during, air)
}

#[test]
fn drop_delay_copy_flip_and_truncate_then_recover() {
    let (during, air) = inject(Effect::Drop);
    assert!(during.is_empty() && lost(&air, Reason::Injected));

    let (during, air) = inject(Effect::Delay(3_000_000));
    assert_eq!(during, [vec![0x11; 8]]);
    let times: Vec<u64> = air
        .trace()
        .iter()
        .filter(|r| r.event == TraceEvent::Rx)
        .map(|r| r.at)
        .collect();
    assert_eq!(times[0], 14 * 32_000 + 100 + 3_000_000);

    let (during, _) = inject(Effect::Copies(3));
    assert_eq!(during.len(), 3);

    let (during, _) = inject(Effect::FlipBit(9));
    let mut flipped = vec![0x11; 8];
    flipped[1] ^= 2;
    assert_eq!(during, [flipped]);

    let (during, _) = inject(Effect::Truncate(3));
    assert_eq!(during, [vec![0x11; 3]]);
    // Cut to nothing, then flipped: nothing to flip.
    let (mut air, a, b) = pair(Limits::default());
    air.add_rule(Rule::always(Effect::Truncate(0))).unwrap();
    air.add_rule(Rule::always(Effect::FlipBit(1))).unwrap();
    assert_eq!(send(&mut air, a, b, &[1]), [Vec::<u8>::new()]);
}

#[test]
fn reordering_waits_for_later_frames_or_a_deadline() {
    let (mut air, a, b) = pair(Limits::default());
    let first_only = Rule {
        until: Until::At(1),
        ..Rule::always(Effect::Reorder {
            after: 2,
            deadline_ns: 1_000_000_000,
        })
    };
    air.add_rule(first_only).unwrap();
    assert!(send(&mut air, a, b, &[1]).is_empty(), "held");
    assert_eq!(send(&mut air, a, b, &[2]), [vec![2]]);
    assert_eq!(send(&mut air, a, b, &[3]), [vec![3], vec![1]], "released");

    let (mut air, a, b) = pair(Limits::default());
    let held = Rule::always(Effect::Reorder {
        after: 9,
        deadline_ns: 20_000_000,
    });
    air.add_rule(held).unwrap();
    assert!(send(&mut air, a, b, &[4]).is_empty());
    air.run_until(40_000_000).unwrap();
    assert_eq!(frames(&mut air, b), [vec![4]], "released by the deadline");
}

#[test]
fn switching_off_loses_and_switching_on_recovers() {
    let (mut air, a, b) = pair(Limits::default());
    air.add_rule(Rule::always(Effect::Delay(1_000_000)))
        .unwrap();
    air.port(a).transmit(&[1]).unwrap();
    air.run_until(500_000).unwrap();
    air.port(b).set_alarm(5_000).unwrap();
    // Off while the frame waits to be handed over.
    air.port(b).set_channel(None).unwrap();
    air.run_until(10_000_000).unwrap();
    assert!(lost(&air, Reason::NotListening));
    assert_eq!(events(&mut air, b), [], "the alarm went with the radio");
    assert_eq!(air.port(b).transmit(&[1]), Err(AirError::Off));
    assert_eq!(air.port(b).channel_clear(), Err(AirError::Off));
    air.port(b).set_channel(Some(channel())).unwrap();
    assert_eq!(send(&mut air, a, b, &[2]), [vec![2]]);
}

#[test]
fn distance_and_noise_and_damage() {
    let (mut air, a, b) = pair(Limits::default());
    let set = |air: &mut Air, loss_cdb| {
        let link = Link {
            loss_cdb,
            delay_ns: 100,
        };
        air.set_link(a, b, Some(link)).unwrap();
    };
    // Below the noise: out of range, no record.
    set(&mut air, 11_000);
    let before = air.trace().len();
    assert!(send(&mut air, a, b, &[1]).is_empty());
    assert_eq!(air.trace().len(), before + 1);
    // Above the noise, below sensitivity.
    set(&mut air, 9_600);
    assert!(send(&mut air, a, b, &[2]).is_empty() && lost(&air, Reason::TooWeak));
    // No link at all.
    air.set_link(a, b, None).unwrap();
    assert!(send(&mut air, a, b, &[3]).is_empty());
    set(&mut air, 6_000);
    assert_eq!(send(&mut air, a, b, &[4]), [vec![4]], "recovery");
}

/// An interferer 6 dB below the signal: frames survive the capture margin but
/// bytes are damaged.
fn damaged(accepts_bad_fcs: bool) -> (Air, Vec<(RadioEvent, Vec<u8>)>, DeviceId, DeviceId) {
    let mut air = Air::new(11, Limits::default());
    let mut spec = DeviceSpec::radio(Profile::ieee802154());
    let a = air.add_device(spec).unwrap();
    spec.accepts_bad_fcs = accepts_bad_fcs;
    let b = air.add_device(spec).unwrap();
    let noise = air
        .add_device(DeviceSpec::interferer(channel(), Pattern::Constant, 0))
        .unwrap();
    let link = |loss_cdb| {
        Some(Link {
            loss_cdb,
            delay_ns: 0,
        })
    };
    air.set_link(a, b, link(6_000)).unwrap();
    air.set_link(noise, b, link(6_350)).unwrap();
    for d in [a, b] {
        air.port(d).set_channel(Some(channel())).unwrap();
    }
    air.port(a).transmit(&[0; 100]).unwrap();
    air.run_until(10_000_000).unwrap();
    let got = events(&mut air, b);
    (air, got, noise, b)
}

#[test]
fn bit_errors_drop_the_frame_or_show_a_bad_check_sequence() {
    let (air, got, _, _) = damaged(false);
    assert!(got.is_empty() && lost(&air, Reason::BitErrors));
    let (mut air, got, noise, b) = damaged(true);
    assert!(matches!(
        got[0].0,
        RadioEvent::Received { fcs_ok: false, .. }
    ));
    assert_ne!(got[0].1, vec![0; 100]);
    assert!(air
        .trace()
        .iter()
        .any(|r| r.event == TraceEvent::Fault(Fault::BitErrors)));
    // The interferer goes: clean again.
    air.set_link(noise, b, None).unwrap();
    let a = DeviceId(0);
    assert_eq!(send(&mut air, a, b, &[0; 100]), [vec![0; 100]]);
}

#[test]
fn a_busy_channel_is_seen_and_a_hidden_sender_is_not() {
    // a and c both reach b and cannot hear each other.
    let (mut air, a, b) = pair(Limits::default());
    let c = air
        .add_device(DeviceSpec::radio(Profile::ieee802154()))
        .unwrap();
    air.port(c).set_channel(Some(channel())).unwrap();
    let link = Link {
        loss_cdb: 6_000,
        delay_ns: 100,
    };
    air.set_link(c, b, Some(link)).unwrap();
    assert!(air.port(b).channel_clear().unwrap());
    air.port(a).transmit(&[1; 60]).unwrap();
    air.run_until(100_000).unwrap();
    assert!(!air.port(b).channel_clear().unwrap());
    assert!(air.port(c).channel_clear().unwrap(), "hidden");
    air.port(c).transmit(&[2; 60]).unwrap();
    air.run_until(10_000_000).unwrap();
    assert!(frames(&mut air, b).is_empty() && lost(&air, Reason::Collision));
    // Much stronger, the first is captured.
    let near = Link {
        loss_cdb: 3_000,
        delay_ns: 100,
    };
    air.set_link(a, b, Some(near)).unwrap();
    events(&mut air, a);
    events(&mut air, c);
    air.port(a).transmit(&[3; 60]).unwrap();
    air.port(c).transmit(&[4; 60]).unwrap();
    air.run_until(20_000_000).unwrap();
    assert_eq!(frames(&mut air, b), [vec![3; 60]]);
}

#[test]
fn a_full_queue_is_counted_and_draining_recovers() {
    let limits = Limits {
        queue: 2,
        ..Limits::default()
    };
    let (mut air, a, b) = pair(limits);
    for i in 0..5u8 {
        events(&mut air, a);
        air.port(a).transmit(&[i]).unwrap();
        air.run_until(air.now() + 2_000_000).unwrap();
    }
    assert!(lost(&air, Reason::Overflow));
    let got = events(&mut air, b);
    assert_eq!(got[0].0, RadioEvent::Overflow { dropped: 3 });
    assert_eq!(got.len(), 3);
    assert_eq!(send(&mut air, a, b, &[9]), [vec![9]]);
}

#[test]
fn a_short_buffer_keeps_the_frame_and_one_frame_is_outstanding() {
    let (mut air, a, b) = pair(Limits::default());
    let id = air.port(a).transmit(&[5; 10]).unwrap();
    assert_eq!(air.port(a).transmit(&[5]), Err(AirError::Busy));
    air.run_until(10_000_000).unwrap();
    let mut short = [0; 9];
    assert_eq!(
        air.port(b).next_event(&mut short),
        Err(AirError::BufferTooSmall { needed: 10 })
    );
    assert_eq!(frames(&mut air, b), [vec![5; 10]]);
    // Still busy until the completion is read.
    assert_eq!(air.port(a).transmit(&[5]), Err(AirError::Busy));
    assert_eq!(events(&mut air, a)[0].0, RadioEvent::TxDone { id });
    assert!(air.port(a).transmit(&[5]).is_ok());
}

#[test]
fn what_is_refused() {
    let (mut air, a, b) = pair(Limits::default());
    let noise = air
        .add_device(DeviceSpec::interferer(channel(), Pattern::Constant, 0))
        .unwrap();
    let nobody = DeviceId(99);
    assert_eq!(air.port(noise).transmit(&[1]), Err(AirError::UnknownDevice));
    assert_eq!(air.port(nobody).now_us(), Err(AirError::UnknownDevice));
    assert_eq!(air.set_link(a, a, None), Err(AirError::InvalidValue));
    assert_eq!(air.set_link(a, nobody, None), Err(AirError::UnknownDevice));
    for link in [(20_001, 0), (0, 10_000_001)] {
        let link = Link {
            loss_cdb: link.0,
            delay_ns: link.1,
        };
        assert_eq!(air.set_link(a, b, Some(link)), Err(AirError::InvalidValue));
    }
    assert_eq!(air.port(a).transmit(&[]), Err(AirError::BadLength));
    assert_eq!(air.port(a).transmit(&[0; 128]), Err(AirError::BadLength));
    assert_eq!(air.port(a).set_alarm(u64::MAX), Err(AirError::InvalidValue));
    assert_eq!(
        air.port(a).set_alarm(u64::MAX / 1_000),
        Err(AirError::InvalidValue)
    );
    for _ in 0..8 {
        air.port(a).set_alarm(1).unwrap();
    }
    assert_eq!(
        air.port(a).set_alarm(1),
        Err(AirError::LimitReached(Limit::Alarms))
    );
    assert_eq!(air.run_until(u64::MAX), Err(AirError::InvalidValue));
    air.run_until(10).unwrap();
    assert_eq!(air.run_until(9), Err(AirError::InvalidValue));
    assert_eq!(air.at(9, Action::Heal), Err(AirError::InvalidValue));
    assert_eq!(air.at(u64::MAX, Action::Heal), Err(AirError::InvalidValue));
    assert_eq!(air.clear(RuleId(0)), Err(AirError::InvalidValue));
    for action in [
        Action::Partition(vec![nobody]),
        Action::Partition(vec![a; 4]),
        Action::Clear(RuleId(0)),
        Action::SetLink(a, a, None),
        Action::Listen(noise, None),
        Action::Jump(noise, 0),
        Action::Drift(noise, 0),
        Action::Jump(a, u64::MAX),
        Action::Drift(a, 500_001),
    ] {
        assert!(air.at(20, action.clone()).is_err(), "{action:?}");
    }
    let bad = |effect| Rule::always(effect);
    for rule in [
        bad(Effect::Copies(1)),
        bad(Effect::Copies(17)),
        bad(Effect::Reorder {
            after: 0,
            deadline_ns: 1,
        }),
        Rule {
            chance_ppb: 1_000_000_001,
            ..bad(Effect::Drop)
        },
        Rule {
            from: Some(nobody),
            ..bad(Effect::Drop)
        },
    ] {
        assert!(air.add_rule(rule).is_err(), "{rule:?}");
    }
    assert!(air.trace().is_empty() && air.unfired() == 0);
    assert_eq!(format!("{}", AirError::Livelock), "simulated air: Livelock");
}

#[test]
fn bad_devices_are_refused() {
    let limits = Limits {
        devices: 1,
        ..Limits::default()
    };
    let mut air = Air::new(1, limits);
    let good = DeviceSpec::radio(Profile::ieee802154());
    let with = |change: fn(&mut DeviceSpec)| {
        let mut spec = good;
        change(&mut spec);
        spec
    };
    for spec in [
        with(|s| s.tx_cdbm = 3_001),
        with(|s| s.drift_ppb = -500_001),
        with(|s| s.clock_offset_ns = u64::MAX),
        with(|s| s.profile.max_frame = 0),
        with(|s| {
            s.profile.airtime = Airtime::Linear {
                overhead_bytes: 0,
                byte_ns: 0,
            }
        }),
        with(|s| {
            s.profile.airtime = Airtime::Linear {
                overhead_bytes: u32::MAX,
                byte_ns: u32::MAX,
            }
        }),
        with(|s| s.profile.turnaround_ns = 10_000_001),
        with(|s| s.profile.capture_cdb = 3_001),
        with(|s| s.profile.sensitivity_cdbm = 1),
        with(|s| s.profile.noise_cdbm = -20_001),
        with(|s| s.profile.cca_cdbm = 1),
        with(|s| s.profile = Profile::wifi_ofdm(0, false)),
        DeviceSpec::interferer(
            channel(),
            Pattern::Periodic {
                on_ns: 0,
                period_ns: 9_999,
            },
            0,
        ),
        DeviceSpec::interferer(
            channel(),
            Pattern::Periodic {
                on_ns: 20_000,
                period_ns: 10_000,
            },
            0,
        ),
        DeviceSpec::interferer(
            channel(),
            Pattern::Bursty {
                slot_ns: 9_999,
                on_ppb: 0,
            },
            0,
        ),
    ] {
        assert_eq!(
            air.add_device(spec),
            Err(AirError::InvalidValue),
            "{spec:?}"
        );
    }
    air.add_device(good).unwrap();
    assert_eq!(
        air.add_device(good),
        Err(AirError::LimitReached(Limit::Devices))
    );
    assert_eq!(Channel::ieee802154(10), None);
    assert_eq!(Channel::ieee802154(27), None);
    assert_eq!(Channel::ble_rf(39).unwrap().center_khz, 2_480_000);
    assert_eq!(Channel::ble_rf(40), None);
    assert_eq!(Channel::wifi_2ghz(14), None);
    assert_eq!(Channel::wifi_2ghz(0), None);
}

/// A run that hits a bound ends, and stays ended.
#[test]
fn bounds_end_the_run() {
    let cases = [
        (
            Limits {
                trace_records: 1,
                ..Limits::default()
            },
            AirError::TraceFull,
        ),
        (
            Limits {
                trace_bytes: 40,
                ..Limits::default()
            },
            AirError::TraceFull,
        ),
        (
            Limits {
                budget: 1,
                ..Limits::default()
            },
            AirError::BudgetExhausted,
        ),
    ];
    for (limits, expected) in cases {
        let (mut air, a, _) = pair(limits);
        air.port(a).transmit(&[1]).unwrap();
        assert_eq!(air.run_until(10_000_000), Err(expected));
        assert_eq!(air.step(), Err(expected));
        assert_eq!(air.finish(), Err(expected));
        assert_eq!(air.port(a).transmit(&[1]), Err(expected));
    }
    // Work at one instant without end.
    let limits = Limits {
        rounds: 3,
        ..Limits::default()
    };
    let (mut air, a, _) = pair(limits);
    let livelock = loop {
        air.port(a).set_alarm(0).unwrap_or(());
        match air.step() {
            Ok(_) => {
                events(&mut air, a);
            }
            Err(error) => break error,
        }
    };
    assert_eq!(livelock, AirError::Livelock);
    // A delay that passes the end of time.
    let (mut air, a, _) = pair(Limits::default());
    air.add_rule(Rule::always(Effect::Delay(u64::MAX))).unwrap();
    air.port(a).transmit(&[1]).unwrap();
    assert_eq!(air.run_until(10_000_000), Err(AirError::TimeOverflow));
    // Events waiting.
    let limits = Limits {
        pending_events: 1,
        script: 2,
        ..Limits::default()
    };
    let (mut air, a, _) = pair(limits);
    let full = Err(AirError::LimitReached(Limit::PendingEvents));
    assert_eq!(air.port(a).transmit(&[1]).map(|_| ()), full);
    air.at(1, Action::Heal).unwrap();
    assert_eq!(air.at(1, Action::Heal), full);
    assert_eq!(air.port(a).set_alarm(1), full);
    air.add_rule(Rule::always(Effect::Drop)).unwrap();
    assert_eq!(
        air.add_rule(Rule::always(Effect::Drop)),
        Err(AirError::LimitReached(Limit::Script))
    );
    assert_eq!(
        air.at(1, Action::Heal),
        Err(AirError::LimitReached(Limit::Script))
    );
    // Copies that do not fit end the run rather than vanish.
    let limits = Limits {
        pending_events: 2,
        ..Limits::default()
    };
    let (mut air, a, _) = pair(limits);
    air.add_rule(Rule::always(Effect::Copies(4))).unwrap();
    air.port(a).transmit(&[1]).unwrap();
    assert_eq!(
        air.run_until(10_000_000),
        Err(AirError::LimitReached(Limit::PendingEvents))
    );
}

/// The canonical encoding of a small run, pinned whole.
#[test]
fn golden_trace() {
    let (mut air, a, b) = pair(Limits::default());
    assert_eq!(send(&mut air, a, b, b"hi"), [b"hi".to_vec()]);
    let mut expected = Vec::new();
    expected.extend(b"SAIR");
    expected.extend([1, 0, 0, 0]);
    expected.extend(5u64.to_le_bytes());
    expected.extend(2u32.to_le_bytes());
    for (at, device, kind, rssi) in [
        (0u64, 0u16, 1u8, i32::MIN),
        (8 * 32_000 + 100, 1, 2, -6_000),
    ] {
        expected.extend(at.to_le_bytes());
        expected.extend(1u64.to_le_bytes());
        expected.extend(device.to_le_bytes());
        expected.extend([kind, 0]);
        expected.extend(2_425_000u32.to_le_bytes());
        expected.extend(rssi.to_le_bytes());
        expected.extend(2u32.to_le_bytes());
        expected.extend(b"hi");
    }
    assert_eq!(encode_trace(air.seed(), air.trace()), expected);
}

/// A radio that answers the instant a frame ends has still received it; one
/// that started sending before the end has not.
#[test]
fn answering_at_once_does_not_unhear() {
    let (mut air, a, b) = pair(Limits::default());
    air.set_link(
        a,
        b,
        Some(Link {
            loss_cdb: 6_000,
            delay_ns: 0,
        }),
    )
    .unwrap();
    air.port(a).transmit(&[1; 4]).unwrap();
    air.run_until(10 * 32_000 - 1).unwrap();
    // One nanosecond before the arrival, but processed first.
    air.port(b).transmit(&[2]).unwrap();
    air.run_until(10_000_000).unwrap();
    assert!(lost(&air, Reason::Deaf));
    events(&mut air, a);
    events(&mut air, b);
    air.port(a).transmit(&[3; 4]).unwrap();
    let end = air.now() + 10 * 32_000;
    air.run_until(end - 1).unwrap();
    while !frames_pending(&air, end) {
        air.step().unwrap();
    }
    air.port(b).transmit(&[4]).unwrap();
    air.run_until(20_000_000).unwrap();
    assert_eq!(frames(&mut air, b), [vec![3; 4]]);
}

fn frames_pending(air: &Air, at: u64) -> bool {
    air.trace()
        .iter()
        .any(|r| r.event == TraceEvent::Rx && r.at == at)
}

/// A held frame with the shortest wait is handed over by its deadline; no wait
/// at all is refused.
#[test]
fn reorder_with_the_shortest_wait() {
    let (mut air, a, b) = pair(Limits::default());
    air.add_rule(Rule::always(Effect::Reorder {
        after: 1,
        deadline_ns: 1,
    }))
    .unwrap();
    let none = Effect::Reorder {
        after: 1,
        deadline_ns: 0,
    };
    assert_eq!(
        air.add_rule(Rule::always(none)),
        Err(AirError::InvalidValue)
    );
    assert_eq!(send(&mut air, a, b, &[1]), [vec![1]]);
}

/// Rules start when they say; a stale deadline does nothing; a frame held
/// back is not counted down by earlier ones; and the end of time is refused.
#[test]
fn edges_of_rules_holding_and_time() {
    let (mut air, a, b) = pair(Limits::default());
    air.add_rule(Rule {
        from_ns: 1_000_000,
        ..Rule::always(Effect::Drop)
    })
    .unwrap();
    assert_eq!(send(&mut air, a, b, &[1]), [vec![1]], "not yet");
    assert!(send(&mut air, a, b, &[2]).is_empty());

    // Each is released by its own deadline; an earlier one handed over does
    // not count down a later one.
    let (mut air, a, b) = pair(Limits::default());
    air.add_rule(Rule::always(Effect::Reorder {
        after: 3,
        deadline_ns: 10_000_000,
    }))
    .unwrap();
    for i in 1..=3u8 {
        send(&mut air, a, b, &[i]);
    }
    air.run_until(100_000_000).unwrap();
    let got: Vec<u8> = air
        .trace()
        .iter()
        .filter(|r| r.event == TraceEvent::Rx)
        .map(|r| r.bytes[0])
        .collect();
    assert_eq!(got, [1, 2, 3]);

    // Released by a later frame: the deadline still queued does nothing.
    let (mut air, a, b) = pair(Limits::default());
    air.add_rule(Rule {
        until: Until::At(1),
        ..Rule::always(Effect::Reorder {
            after: 1,
            deadline_ns: 500_000_000,
        })
    })
    .unwrap();
    send(&mut air, a, b, &[1]);
    assert_eq!(send(&mut air, a, b, &[2]), [vec![2], vec![1]]);
    air.run_until(1_000_000_000).unwrap();
    assert!(frames(&mut air, b).is_empty());

    // Long after it last sent, a radio hears again.
    events(&mut air, b);
    air.port(b).transmit(&[7]).unwrap();
    air.run_until(air.now() + 6_000_000).unwrap();
    assert_eq!(send(&mut air, a, b, &[3]), [vec![3]]);
    air.run_until(1_100_000_000).unwrap();
    assert_eq!(send(&mut air, a, b, &[4]), [vec![4]]);

    air.run_until((1 << 63) - 1).unwrap();
    events(&mut air, a);
    assert_eq!(air.port(a).transmit(&[5]), Err(AirError::InvalidValue));
}

/// Run one frame through these rules; what `b` got, and the rules left unfired
/// (by `finish`, which must agree).
fn combined(effects: &[Effect], until: u64) -> (Vec<Vec<u8>>, usize) {
    let (mut air, a, b) = pair(Limits::default());
    for &effect in effects {
        air.add_rule(Rule::always(effect)).expect("sound");
    }
    air.port(a).transmit(&[0x11; 4]).expect("free");
    air.run_until(until).expect("runs");
    let unfired = air.unfired();
    let ended = match unfired {
        0 => Ok(()),
        count => Err(AirError::Unfired { count }),
    };
    assert_eq!(air.finish(), ended);
    (frames(&mut air, b), unfired)
}

const HOLD: Effect = Effect::Reorder {
    after: 1,
    deadline_ns: 1_000_000,
};

/// A held frame still gets its delay and its copies, and their rules fire when
/// it is let go; until then they are reported.
#[test]
fn a_held_frame_keeps_its_delay_and_copies() {
    let late = Effect::Delay(5_000_000);
    let frame = vec![0x11; 4];
    for order in [[HOLD, late], [late, HOLD]] {
        // Released by its deadline at about 1.3 ms, delivered 5 ms later.
        assert_eq!(combined(&order, 500_000), (vec![], 1), "still held");
        assert_eq!(combined(&order, 5_000_000), (vec![], 0), "late");
        assert_eq!(combined(&order, 9_000_000), (vec![frame.clone()], 0));
    }
    assert_eq!(
        combined(&[HOLD, Effect::Copies(3)], 9_000_000),
        (vec![frame.clone(); 3], 0)
    );
    assert_eq!(
        combined(&[Effect::Copies(2), HOLD, late], 9_000_000),
        (vec![frame.clone(); 2], 0)
    );
    // Released by a later frame instead of by time.
    let (mut air, a, b) = pair(Limits::default());
    let first = Rule {
        until: Until::At(1),
        ..Rule::always(Effect::Reorder {
            after: 1,
            deadline_ns: 1_000_000_000,
        })
    };
    let twice = Rule {
        until: Until::At(1),
        ..Rule::always(Effect::Copies(2))
    };
    air.add_rule(first).unwrap();
    air.add_rule(twice).unwrap();
    assert!(send(&mut air, a, b, &[1]).is_empty());
    assert_eq!(air.unfired(), 1);
    assert_eq!(send(&mut air, a, b, &[2]), [vec![2], vec![1], vec![1]]);
    assert_eq!(air.finish(), Ok(()));
}

/// A rule that changes nothing has not fired.
#[test]
fn a_fault_without_an_effect_is_reported() {
    let at = 9_000_000;
    let frame = vec![0x11; 4];
    let flip = Effect::FlipBit(0);
    for effects in [[Effect::Drop, flip], [flip, Effect::Drop]] {
        assert_eq!(combined(&effects, at), (vec![], 1));
    }
    assert_eq!(combined(&[Effect::Drop, Effect::Drop], at), (vec![], 1));
    assert_eq!(
        combined(&[Effect::Copies(3), Effect::Copies(2)], at),
        (vec![frame.clone(); 2], 1)
    );
    assert_eq!(combined(&[HOLD, HOLD], at), (vec![frame.clone()], 1));
    // Nothing to cut, nothing to flip.
    assert_eq!(
        combined(&[Effect::Truncate(4)], at),
        (vec![frame.clone()], 1)
    );
    assert_eq!(
        combined(&[Effect::Truncate(2), Effect::Truncate(3)], at),
        (vec![vec![0x11; 2]], 1)
    );
    assert_eq!(
        combined(&[Effect::Truncate(0), flip], at),
        (vec![vec![]], 1)
    );
    // Flipped and then cut off, or flipped back.
    assert_eq!(
        combined(&[Effect::FlipBit(24), Effect::Truncate(2)], at),
        (vec![vec![0x11; 2]], 1)
    );
    assert_eq!(
        combined(&[flip, Effect::Truncate(2)], at),
        (vec![vec![0x10, 0x11]], 0)
    );
    assert_eq!(combined(&[flip, flip], at), (vec![frame], 2));
    assert_eq!(
        Air::new(1, Limits::default()).add_rule(Rule::always(Effect::Delay(0))),
        Err(AirError::InvalidValue)
    );
}

/// Airtime of any length saturates and does not overflow.
#[test]
fn airtime_of_a_huge_frame_saturates() {
    for n in [usize::MAX, usize::MAX / 8, usize::MAX / 1_000] {
        let time = Profile::wifi_ofdm(1, true).airtime.of(n);
        assert_eq!(time, u64::MAX, "{n}");
    }
    assert_eq!(Profile::ieee802154().airtime.of(usize::MAX), u64::MAX);
}
