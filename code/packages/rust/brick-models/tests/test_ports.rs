//! The three port models on their own: the `BvDomain` form against the native form on every state
//! and input of small widths, each against its third oracle, every wrong model different from the
//! right one, and the parameter bounds.

use brick_models::models::{gpio, input_sync, port_latch};
use hw_proof::{BvDomain, Concrete, NativeIo, NativeOut, Pred, Spec, SpecIo};

fn lanes(v: u64, n: usize) -> Vec<u64> {
    (0..n).map(|k| (v >> k) & 1).collect()
}

fn word(v: &[u64]) -> u64 {
    v.iter().enumerate().map(|(k, l)| (l & 1) << k).sum()
}

/// Evaluate a `Spec` on one state and one value per input port: `(outputs, next)`.
fn run<S: Spec>(
    m: &S,
    widths: &[usize],
    inputs: &[u64],
    state: u64,
    state_bits: usize,
) -> (Vec<u64>, u64) {
    let mut d = Concrete::new();
    let io = SpecIo {
        inputs: widths
            .iter()
            .zip(inputs)
            .map(|(&w, &v)| lanes(v, w))
            .collect(),
        state: lanes(state, state_bits),
    };
    let out = m.eval(&mut d, &io);
    assert!(d.fault().is_none());
    (
        out.outputs.iter().map(|o| word(o)).collect(),
        word(&out.next.expect("a sequential model has a next state")),
    )
}

/// Every state and input vector of the given port widths.
fn every(widths: &[usize], state_bits: usize, mut f: impl FnMut(u64, &[u64])) {
    let total: usize = widths.iter().sum::<usize>() + state_bits;
    for code in 0..(1u64 << total) {
        let mut at = 0;
        let mut inputs = Vec::new();
        for &w in widths {
            inputs.push((code >> at) & ((1 << w) - 1));
            at += w;
        }
        f(code >> at, &inputs);
    }
}

fn agrees<S: Spec>(
    spec: &S,
    native: &dyn Fn(&NativeIo) -> NativeOut,
    widths: &[usize],
    bits: usize,
) {
    every(widths, bits, |state, inputs| {
        let n = native(&NativeIo {
            inputs: inputs.to_vec(),
            state,
        });
        assert_eq!(
            run(spec, widths, inputs, state, bits),
            (n.outputs, n.next),
            "state {state} inputs {inputs:?}"
        );
    });
}

/// Some state and input where `wrong` answers differently from `right`.
fn differs<A: Spec, B: Spec>(right: &A, wrong: &B, widths: &[usize], bits: usize) -> bool {
    let mut found = false;
    every(widths, bits, |state, inputs| {
        found |= run(right, widths, inputs, state, bits) != run(wrong, widths, inputs, state, bits);
    });
    found
}

#[test]
fn port_latch_forms_agree_and_every_fault_differs() {
    for readback in [false, true] {
        for width in [1u64, 2, 3] {
            let p = port_latch::Params { width, readback };
            let w = width as usize;
            let widths = [1, 1, 1, w];
            let m = port_latch::LatchModel::new(p);
            agrees(&m, &port_latch::native(p), &widths, p.state_bits());
            use port_latch::Fault::*;
            for fault in [WriteEnableInverted, ResetMissing, ReadbackReturnsInput] {
                let wrong = port_latch::LatchModel::wrong(p, fault);
                // the read-port fault has no port to act on without readback
                assert_eq!(
                    differs(&m, &wrong, &widths, p.state_bits()),
                    readback || fault != ReadbackReturnsInput,
                    "{fault:?} readback={readback}"
                );
            }
        }
    }
}

#[test]
fn input_sync_forms_agree_and_every_fault_differs() {
    for width in [1u64, 2, 3] {
        let p = input_sync::Params { width };
        let w = width as usize;
        let widths = [1, 1, w];
        let m = input_sync::SyncModel::new(p);
        agrees(&m, &input_sync::native(p), &widths, p.state_bits());
        use input_sync::Fault::*;
        for fault in [ResetMissing, OneStage, PinDirect] {
            let wrong = input_sync::SyncModel::wrong(p, fault);
            assert!(differs(&m, &wrong, &widths, p.state_bits()), "{fault:?}");
        }
    }
}

#[test]
fn input_sync_machine_matches_the_closed_form_over_every_short_history() {
    // Every history of five clocks of (rst, 1-bit pin): 4^5 = 1024 of them.
    let p = input_sync::Params { width: 1 };
    let f = input_sync::native(p);
    for code in 0..1024u64 {
        let history: Vec<(bool, u64)> = (0..5)
            .map(|t| {
                let c = (code >> (2 * t)) & 3;
                (c & 1 == 1, c >> 1)
            })
            .collect();
        let mut state = 0;
        for (t, &(rst, pin)) in history.iter().enumerate() {
            let n = f(&NativeIo {
                inputs: vec![0, u64::from(rst), pin],
                state,
            });
            assert_eq!(
                Some(n.outputs[0]),
                input_sync::delayed(&history, t),
                "{code}"
            );
            state = n.next;
        }
    }
    assert_eq!(input_sync::delayed(&[], 0), None);
}

#[test]
fn gpio_forms_agree_on_every_state_and_every_fault_differs() {
    for (width, dir) in [(1u64, true), (1, false), (2, true)] {
        let p = gpio::Params { width, dir };
        let w = width as usize;
        let widths = [1, 1, 1, 1, 2, w, w];
        let m = gpio::GpioModel::new(p);
        agrees(&m, &gpio::native(p), &widths, p.state_bits());
        use gpio::Fault::*;
        for fault in [
            WriteEnableInverted,
            ResetMissing,
            ReadbackReturnsPin,
            DirectionInverted,
            PinDirect,
        ] {
            let wrong = gpio::GpioModel::wrong(p, fault);
            assert!(differs(&m, &wrong, &widths, p.state_bits()), "{fault:?}");
        }
    }
}

#[test]
fn gpio_machine_matches_the_port_file_over_random_accesses() {
    for (width, dir) in [(4u64, true), (16, true), (8, false)] {
        let p = gpio::Params { width, dir };
        let f = gpio::native(p);
        let mask = (1u64 << width) - 1;
        let mut file = gpio::PortFile::new(p);
        let mut state = 0u64;
        let mut x = 0x1234_5678_9abc_def1u64;
        for _ in 0..5000 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let rst = x & 31 == 0;
            let (sel, we) = (x >> 5 & 1 == 1, x >> 6 & 1 == 1);
            let addr = (x >> 7 & 3) as u8;
            let wdata = (x >> 9) & mask;
            let pin = (x >> 27) & mask;
            if rst {
                file.reset();
            }
            let n = f(&NativeIo {
                inputs: vec![
                    0,
                    u64::from(rst),
                    u64::from(sel),
                    u64::from(we),
                    u64::from(addr),
                    wdata,
                    pin,
                ],
                state,
            });
            let (out, oe) = file.pins();
            assert_eq!(n.outputs, vec![file.read(addr), out, oe]);
            if !rst {
                file.clock((sel && we).then_some((addr, wdata)), pin);
            }
            state = n.next;
        }
    }
}

#[test]
fn latch_cell_matches_the_native_model() {
    let p = port_latch::Params {
        width: 4,
        readback: true,
    };
    let f = port_latch::native(p);
    let mut cell = port_latch::LatchCell::new();
    let mut state = 0;
    for t in 0..2000u64 {
        let rst = t % 29 == 0;
        let we = t % 3 == 0;
        let d = (t * 7 + 3) & 15;
        let n = f(&NativeIo {
            inputs: vec![0, u64::from(rst), u64::from(we), d],
            state,
        });
        assert_eq!(n.outputs, vec![cell.pins(rst); 2]);
        cell.clock(rst, we, d, 4);
        state = n.next;
    }
}

#[test]
fn reset_predicates_read_the_rst_port() {
    let mut d = Concrete::new();
    let io = SpecIo {
        inputs: vec![vec![0], vec![1]],
        state: vec![0],
    };
    assert_eq!(port_latch::LatchRst.eval(&mut d, &io), vec![1]);
    assert_eq!(input_sync::SyncRst.eval(&mut d, &io), vec![1]);
    assert_eq!(gpio::GpioRst.eval(&mut d, &io), vec![1]);
}

#[test]
fn parameters_out_of_range_are_refused() {
    for width in [0, 17, u64::MAX] {
        assert!(port_latch::Params {
            width,
            readback: true
        }
        .check()
        .is_err());
        assert!(input_sync::Params { width }.check().is_err());
        assert!(gpio::Params { width, dir: true }.check().is_err());
    }
    assert!(port_latch::Params {
        width: 16,
        readback: false
    }
    .check()
    .is_ok());
    assert_eq!(
        gpio::Params {
            width: 4,
            dir: true
        }
        .state_bits(),
        16
    );
    assert_eq!(
        gpio::Params {
            width: 4,
            dir: false
        }
        .state_bits(),
        12
    );
}

#[test]
fn every_model_file_lists_itself() {
    for (files, name) in [
        (port_latch::FILES, "port_latch.rs"),
        (input_sync::FILES, "input_sync.rs"),
        (gpio::FILES, "gpio.rs"),
    ] {
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].0, name);
        assert!(files[0].1.contains("pub const FILES"));
    }
}

#[test]
fn a_width_of_64_or_more_is_refused_never_given_a_wrong_mask() {
    // Run under `--release` as well: these are `assert!`s, not `debug_assert!`s.
    fn refused(f: impl FnOnce() + std::panic::UnwindSafe) -> bool {
        std::panic::catch_unwind(f).is_err()
    }
    for width in [0, 17, 63, 64, 65, 128, u64::MAX] {
        let l = port_latch::Params {
            width,
            readback: true,
        };
        let s = input_sync::Params { width };
        let g = gpio::Params { width, dir: true };
        assert!(refused(move || drop(port_latch::native(l))), "{width}");
        assert!(
            refused(move || {
                let _ = port_latch::LatchModel::new(l);
            }),
            "{width}"
        );
        assert!(
            refused(move || port_latch::LatchCell::new().clock(false, true, 1, width)),
            "{width}"
        );
        assert!(refused(move || drop(input_sync::native(s))), "{width}");
        assert!(
            refused(move || {
                let _ = input_sync::SyncModel::new(s);
            }),
            "{width}"
        );
        assert!(refused(move || drop(gpio::native(g))), "{width}");
        assert!(
            refused(move || {
                let _ = gpio::GpioModel::new(g);
            }),
            "{width}"
        );
        assert!(refused(move || drop(gpio::PortFile::new(g))), "{width}");
        // the public fields let a model be written without its constructor: evaluating it
        // still reaches the refusing mask
        let raw = port_latch::LatchModel {
            p: l,
            fault: port_latch::Fault::None,
        };
        assert!(
            refused(move || {
                run(&raw, &[1, 1, 1, 1], &[0, 0, 0, 0], 0, 1);
            }),
            "{width}"
        );
    }
}
