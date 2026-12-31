//! The `vga-timing` model, run on its own: the `BvDomain` form against the native form on every
//! state (in range or not) and both reset values, the state machine against the counter-free closed
//! form, each wrong model against the right one, the part-2 sequence check, and the bounds.

use brick_models::models::vga_timing::{
    check_sequence, frame_pins, machine_next, machine_pins, native, shape, Axis, AxisTrace, Fault,
    Params, VgaInRange, VgaModel, VgaRst, FILES, MAX_TOTAL,
};
use hw_proof::{BvDomain, Concrete, NativeIo, Pred, Spec, SpecIo};

/// A small picture, 6 x 3 in total, with the given polarities.
fn twin(h_pos: bool, v_pos: bool) -> Params {
    Params {
        h: Axis {
            visible: 2,
            front: 0,
            sync: 2,
            back: 2,
        },
        v: Axis {
            visible: 1,
            front: 0,
            sync: 2,
            back: 0,
        },
        h_pos,
        v_pos,
    }
}

/// Bit lane `k` of `v` as a 0/1 word per bit (pattern 0 of the bit-sliced concrete domain).
fn lanes(v: u64, n: usize) -> Vec<u64> {
    (0..n).map(|k| (v >> k) & 1).collect()
}

fn word(v: &[u64]) -> u64 {
    v.iter().enumerate().map(|(k, l)| (l & 1) << k).sum()
}

/// The BvDomain model on one state and one `rst`: `(outputs, next)`.
fn run(m: &VgaModel, state: u64, rst: u64) -> (Vec<u64>, u64) {
    let mut d = Concrete::new();
    let io = SpecIo {
        inputs: vec![lanes(0, 1), lanes(rst, 1)],
        state: lanes(state, m.p.state_bits()),
    };
    let out = m.eval(&mut d, &io);
    assert!(d.fault().is_none());
    (
        out.outputs.iter().map(|o| word(o)).collect(),
        word(&out.next.expect("a sequential model has a next state")),
    )
}

#[test]
fn the_bv_model_the_native_model_and_the_state_machine_agree_on_every_state() {
    for (hp, vp) in [(false, false), (true, false), (false, true), (true, true)] {
        let p = twin(hp, vp);
        let (m, f) = (VgaModel::new(p), native(p));
        for state in 0..(1u64 << p.state_bits()) {
            for rst in 0..2u64 {
                let n = f(&NativeIo {
                    inputs: vec![0, rst],
                    state,
                });
                assert_eq!(
                    run(&m, state, rst),
                    (n.outputs.clone(), n.next),
                    "s={state} r={rst}"
                );
            }
        }
    }
}

#[test]
fn the_next_state_is_total_and_every_state_reaches_the_range_within_a_line() {
    // Out-of-range counters (unreachable from reset) are not stuck: they wrap at the next line end,
    // so after at most one line plus one clock every state is inside the picture and stays there.
    let p = twin(false, false);
    for h in 0..8 {
        for v in 0..4 {
            let (mut ch, mut cv) = (h, v);
            for _ in 0..=p.h_total() + 1 {
                (ch, cv) = machine_next(&p, ch, cv);
            }
            assert!(
                ch < p.h_total() && cv < p.v_total(),
                "({h},{v}) -> ({ch},{cv})"
            );
        }
    }
}

#[test]
fn the_closed_form_is_the_machine_from_reset_for_two_frames() {
    let p = twin(true, false);
    let (mut h, mut v) = (0, 0);
    for t in 0..2 * p.h_total() * p.v_total() {
        assert_eq!(machine_pins(&p, h, v), frame_pins(&p, t), "t={t}");
        (h, v) = machine_next(&p, h, v);
    }
    assert_eq!((h, v), (0, 0));
}

#[test]
fn every_wrong_model_differs_from_the_right_one_somewhere() {
    let p = twin(false, false);
    let right = VgaModel::new(p);
    for fault in [
        Fault::SyncOneClock,
        Fault::PorchesSwapped,
        Fault::ActiveOffByOne,
        Fault::LineEndEarly,
        Fault::DeadCorner,
        Fault::OutOfRangeNoWrap,
    ] {
        let wrong = VgaModel::wrong(p, fault);
        let differs = (0..(1u64 << p.state_bits())).any(|s| run(&right, s, 0) != run(&wrong, s, 0));
        assert!(differs, "{fault:?}");
    }
    assert_eq!(VgaModel::wrong(p, Fault::None).fault, Fault::None);
}

#[test]
fn the_real_picture_has_the_textbook_totals() {
    let p = Params::vga_640x480();
    assert_eq!((p.h_total(), p.v_total()), (800, 525));
    assert_eq!((p.h_bits(), p.v_bits(), p.state_bits()), (10, 10, 20));
    let s = shape(&p);
    assert_eq!(s.clocks, 420_000);
    assert_eq!((s.hsync_run, s.hsync_pulses), (96, 525));
    assert_eq!(s.vsync_clocks, 2 * 800);
    assert_eq!(s.active_clocks, 640 * 480);
    assert_eq!((s.line_ends, s.frame_ends), (525, 1));
    let r = check_sequence(&p).unwrap();
    assert_eq!(r.clocks, 840_000);
    assert_eq!(r.observed, s);
}

#[test]
fn the_sequence_check_passes_on_a_grid_of_small_pictures() {
    for visible in 1..=3 {
        for front in 0..=2 {
            for sync in 1..=2 {
                for back in 0..=2 {
                    let a = Axis {
                        visible,
                        front,
                        sync,
                        back,
                    };
                    for (h_pos, v_pos) in [(false, false), (true, true)] {
                        let p = Params {
                            h: a,
                            v: a,
                            h_pos,
                            v_pos,
                        };
                        let r = check_sequence(&p).unwrap_or_else(|e| panic!("{p:?}: {e}"));
                        assert_eq!(r.clocks, 2 * p.h_total() * p.v_total());
                    }
                }
            }
        }
    }
}

#[test]
fn the_bounds_refuse_what_is_out_of_range() {
    let ok = Params::vga_640x480();
    assert!(ok.check().is_ok());
    let mut p = ok;
    p.h.visible = 0;
    assert!(p.check().unwrap_err().contains("h_visible"));
    let mut p = ok;
    p.v.sync = 0;
    assert!(p.check().unwrap_err().contains("v_sync"));
    let mut p = ok;
    p.h.back = MAX_TOTAL;
    assert!(p.check().unwrap_err().contains("total"));
    let mut p = ok;
    p.v.front = u64::MAX;
    assert!(p.check().unwrap_err().contains("total"));
    assert!(check_sequence(&p).is_err());
}

#[test]
fn the_predicates_read_the_reset_input_and_the_counter_range() {
    let p = twin(false, false);
    let mut d = Concrete::new();
    let io = |state: u64, rst: u64| SpecIo {
        inputs: vec![lanes(0, 1), lanes(rst, 1)],
        state: lanes(state, p.state_bits()),
    };
    assert_eq!(VgaRst.eval(&mut d, &io(0, 1))[0] & 1, 1);
    assert_eq!(VgaRst.eval(&mut d, &io(0, 0))[0] & 1, 0);
    let inv = VgaInRange { p };
    let hb = p.h_bits();
    for h in 0..(1u64 << hb) {
        for v in 0..(1u64 << p.v_bits()) {
            let got = inv.eval(&mut d, &io(h | (v << hb), 0))[0] & 1;
            assert_eq!(got == 1, h < p.h_total() && v < p.v_total(), "({h},{v})");
        }
    }
}

#[test]
fn the_file_list_names_this_file() {
    assert_eq!(FILES.len(), 1);
    assert_eq!(FILES[0].0, "vga_timing.rs");
    assert!(FILES[0].1.contains("pub fn machine_next"));
}

#[test]
fn the_real_picture_has_its_pulses_at_the_literal_clocks() {
    // 640x480 at 60 Hz, both pulses negative (a 0): hsync low for h in 656..=751, vsync low for
    // v in 490..=491.  Literal numbers: no helper of the model is used to find them.
    let p = Params::vga_640x480();
    for h in 0..800 {
        let pins = machine_pins(&p, h, 0);
        assert_eq!(!pins.hsync, (656..=751).contains(&h), "h={h}");
        assert_eq!(pins, frame_pins(&p, h), "h={h}");
        assert_eq!(pins.active, h < 640, "h={h}");
        assert_eq!(pins.line_end, h == 799, "h={h}");
    }
    for v in 0..525 {
        let pins = machine_pins(&p, 0, v);
        assert_eq!(!pins.vsync, (490..=491).contains(&v), "v={v}");
        assert_eq!(pins, frame_pins(&p, v * 800), "v={v}");
        assert_eq!(pins.active, v < 480, "v={v}");
    }
    // the last clock of the frame
    let last = machine_pins(&p, 799, 524);
    assert!(last.line_end && last.frame_end);
}

#[test]
fn the_out_of_range_fault_is_invisible_under_the_invariant() {
    // Wrong only at a state the counters never reach: on every in-range state the wrong model is
    // the right one, and on some out-of-range state it differs.
    for p in [twin(false, false), twin(true, true)] {
        let (right, wrong) = (
            VgaModel::new(p),
            VgaModel::wrong(p, Fault::OutOfRangeNoWrap),
        );
        let hb = p.h_bits();
        let mut differs_outside = false;
        for state in 0..(1u64 << p.state_bits()) {
            let (h, v) = (state & ((1 << hb) - 1), state >> hb);
            let same = run(&right, state, 0) == run(&wrong, state, 0);
            if h < p.h_total() && v < p.v_total() {
                assert!(same, "({h},{v})");
            } else if !same {
                differs_outside = true;
            }
        }
        assert!(differs_outside);
    }
    // a power-of-two line has no state past its total: the fault moves to the vertical axis
    let p = Params {
        h: Axis {
            visible: 3,
            front: 1,
            sync: 4,
            back: 0,
        },
        v: Axis {
            visible: 2,
            front: 1,
            sync: 1,
            back: 1,
        },
        h_pos: false,
        v_pos: false,
    };
    assert_eq!(
        (p.h_total(), p.v_total(), p.h_bits(), p.v_bits()),
        (8, 5, 3, 3)
    );
    let (right, wrong) = (
        VgaModel::new(p),
        VgaModel::wrong(p, Fault::OutOfRangeNoWrap),
    );
    let hb = p.h_bits();
    let diff: Vec<u64> = (0..(1u64 << p.state_bits()))
        .filter(|&s| run(&right, s, 0) != run(&wrong, s, 0))
        .collect();
    assert!(!diff.is_empty());
    assert!(diff.iter().all(|s| (s >> hb) >= p.v_total()));
}

/// A waveform from a picture of `visible` active clocks, `front` quiet, `sync` asserted, `back`
/// quiet; the end pin on the last one.
fn trace(visible: usize, front: usize, sync: usize, back: usize) -> AxisTrace {
    let mut samples = Vec::new();
    samples.extend(std::iter::repeat_n((true, false), visible));
    samples.extend(std::iter::repeat_n((false, false), front));
    samples.extend(std::iter::repeat_n((false, true), sync));
    samples.extend(std::iter::repeat_n((false, false), back));
    let end = Some(samples.len() - 1);
    AxisTrace { samples, end }
}

#[test]
fn the_waveform_check_reads_each_length_from_the_waveform() {
    let a = Axis {
        visible: 3,
        front: 2,
        sync: 2,
        back: 1,
    };
    assert!(trace(3, 2, 2, 1).check("h", &a).is_ok());
    // each length wrong in turn is named
    for (bad, what) in [
        (trace(4, 2, 2, 1), "visible"),
        (trace(3, 1, 2, 1), "front porch"),
        (trace(3, 2, 1, 1), "sync length"),
        (trace(3, 2, 2, 2), "back porch"),
        (trace(3, 2, 2, 0), "back porch"),
    ] {
        let e = bad.check("h", &a).unwrap_err();
        assert!(e.contains(what), "{what}: {e}");
    }
    // a pulse before the picture ends, a waveform with no fall, no pulse or no end pin
    let early = AxisTrace {
        samples: vec![(true, true), (true, false), (false, false), (false, false)],
        end: Some(3),
    };
    assert!(early.check("h", &a).is_err());
    let no_fall = AxisTrace {
        samples: vec![(true, false); 4],
        end: Some(3),
    };
    assert!(no_fall.check("h", &a).unwrap_err().contains("never falls"));
    let no_pulse = AxisTrace {
        samples: vec![(true, false), (false, false)],
        end: Some(1),
    };
    assert!(no_pulse
        .check("h", &a)
        .unwrap_err()
        .contains("never asserts"));
    let mut no_end = trace(3, 2, 2, 1);
    no_end.end = None;
    assert!(no_end.check("h", &a).unwrap_err().contains("end pin"));
    // front porch zero and back porch zero are fine
    let b = Axis {
        visible: 1,
        front: 0,
        sync: 1,
        back: 0,
    };
    assert!(trace(1, 0, 1, 0).check("v", &b).is_ok());
}

#[test]
fn parameters_out_of_range_are_refused_in_release_builds_too() {
    // Run under `--release` as well: these are `assert!`s, not `debug_assert!`s.
    use brick_models::models::vga_timing::*;
    use hw_proof::{BvDomain, Concrete, Pred, Spec, SpecIo};
    // `black_box` uses the value, so that the call is not optimised away.
    fn refused<T>(f: impl FnOnce() -> T) -> bool {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            std::hint::black_box(f());
        }))
        .is_err()
    }
    let good = Params::vga_640x480();
    // a zero sync length, a zero visible length, and a total past the limit
    let mut no_sync = good;
    no_sync.h.sync = 0;
    let mut no_picture = good;
    no_picture.v.visible = 0;
    let mut too_long = good;
    too_long.h.back = u64::MAX;
    for p in [no_sync, no_picture, too_long] {
        assert!(p.check().is_err());
        assert!(refused(|| machine_pins(&p, 0, 0)), "pins {p:?}");
        assert!(refused(|| machine_next(&p, 0, 0)), "next {p:?}");
        assert!(refused(|| native(p)), "native {p:?}");
        assert!(refused(|| frame_pins(&p, 0)), "frame {p:?}");
        assert!(refused(|| shape(&p)), "shape {p:?}");
        assert!(refused(|| VgaModel::new(p)), "new {p:?}");
        assert!(refused(|| VgaModel::wrong(p, Fault::None)), "wrong {p:?}");
        // the fields are public, so a model can be written down without `new`
        let model = VgaModel {
            p,
            fault: Fault::None,
        };
        let range = VgaInRange { p };
        let io = SpecIo {
            inputs: vec![vec![0u64], vec![0u64]],
            state: vec![0u64; 2],
        };
        assert!(
            refused(|| {
                let mut d = Concrete::new();
                let _ = model.eval(&mut d, &io);
            }),
            "eval {p:?}"
        );
        assert!(
            refused(|| {
                let mut d = Concrete::new();
                let _ = range.eval(&mut d, &io);
                let _ = d.fault();
            }),
            "in-range {p:?}"
        );
    }
}
