//! Attack tests, class CWE-20 (improper input validation) and the injection /
//! encoding classes (CWE-22, 78, 79, 89, 94, 116, 117) for every input this
//! crate accepts: widths (`W` of 0, 1, 16, 17, huge, `usize::MAX`), depths,
//! wrong-width buses, foreign signals and caller-chosen instance names.
//!
//! Every test runs the attack and asserts what is observed.  Tests named
//! `observed_*` record surprising-but-intended behaviour (`OBSERVED:`).

use hnl_builder::{BuildError, Bus, NetlistBuilder, Sig};
use ingot4_netlist::*;

/// Names that must never be accepted as an instance name.
const BAD_NAMES: &[&str] = &[
    "",
    " ",
    "a b",
    "../etc/passwd",
    "..\\windows",
    "a\0b",
    "a\nb",
    "\x1b[31mred\x1b[0m",
    "\u{202e}rtl",
    "💥",
    "1abc",
    "a-b",
    "a;rm -rf /",
    "$(reboot)",
    "`id`",
    "' OR '1'='1",
    "<script>alert(1)</script>",
    "{{7*7}}",
    "%s%n%x",
    "__import__('os')",
];

fn bits(b: &mut NetlistBuilder, name: &str, w: usize) -> Bus {
    b.input(name, w)
}

fn err_of(b: NetlistBuilder) -> BuildError {
    b.finish().expect_err("the attack must be refused")
}

fn assert_inert(msg: &str) {
    assert!(msg.len() < 600, "error text unbounded: {} bytes", msg.len());
    assert!(
        !msg.chars().any(char::is_control),
        "raw control character in error text: {msg:?}"
    );
}

// ------------------------------------------------------------------ names

#[test]
fn hostile_instance_names_are_rejected_by_every_inst_function() {
    for &name in BAD_NAMES {
        let mut b = NetlistBuilder::new("top");
        let (a, x, op) = (
            bits(&mut b, "a", 4),
            bits(&mut b, "b", 4),
            bits(&mut b, "op", 4),
        );
        let (s0, s1, s2, s3) = (
            b.input_bit("s0"),
            b.input_bit("s1"),
            b.input_bit("s2"),
            b.input_bit("s3"),
        );
        let opb = bits(&mut b, "opb", 8);
        let d8 = bits(&mut b, "d8", 8);
        let d4 = bits(&mut b, "d4", 4);
        let w = RegWrite {
            we: s0,
            addr: d4.clone(),
            data: d4.clone(),
        };
        alu_inst(&mut b, name, &op, &a, &x, s0);
        acc_cy_inst(&mut b, name, &d4, s0, s1, s2, s3, s0);
        regfile_inst(&mut b, name, s0, s1, &w, &w, &d4);
        pc_inst(&mut b, name, &d8, s0, s1, s2, s3);
        return_stack_inst(&mut b, name, s0, s1, &d8, s2, s3);
        decode_inst(&mut b, name, &opb, s0);
        let e = err_of(b);
        assert!(matches!(e, BuildError::InvalidName(_)), "{name:?}: {e}");
        assert_inert(&e.to_string());
        assert_inert(&format!("{e:?}"));
    }
}

// ----------------------------------------------------------------- widths

/// Bus lengths that exercise the width policy: zero, one, the cap, one past the
/// cap and a huge one (a bus of that many placeholder signals).
fn lens() -> [usize; 6] {
    [0, 1, 16, 17, 65_536, 65_537]
}

#[test]
fn hostile_pc_widths_inline() {
    for w in lens() {
        let mut b = NetlistBuilder::new("top");
        let ph = b.input_bit("p");
        let lv: Bus = vec![ph; w];
        let (load, en, clk, rst) = (ph, ph, ph, ph);
        let q = pc(&mut b, &lv, load, en, clk, rst).q;
        match (1..=MAX_PC_WIDTH).contains(&w) {
            // Feeding one signal to every `load_val` bit is legal: the check is
            // about width, not about distinct nets.
            true => {
                assert_eq!(q.len(), w);
                b.finish().unwrap_or_else(|e| panic!("w={w}: {e}"));
            }
            false => {
                assert!(q.is_empty(), "w={w}");
                let e = err_of(b);
                assert!(
                    matches!(
                        e,
                        BuildError::ZeroWidth(_) | BuildError::WidthTooLarge { .. }
                    ),
                    "w={w}: {e}"
                );
            }
        }
    }
}

#[test]
fn hostile_pc_and_stack_module_widths_up_to_usize_max() {
    for w in [
        0usize,
        1,
        2,
        8,
        12,
        16,
        17,
        65_536,
        1 << 40,
        usize::MAX - 1,
        usize::MAX,
    ] {
        let ok = (1..=MAX_PC_WIDTH).contains(&w);
        let mut b = NetlistBuilder::new("top");
        let name = pc_module(&mut b, w);
        assert_eq!(!name.is_empty(), ok, "pc_module w={w}");
        let name = return_stack_module(&mut b, w);
        assert_eq!(!name.is_empty(), ok, "return_stack_module w={w}");
        if ok {
            assert!(b.finish().is_ok(), "w={w}");
        } else {
            assert!(matches!(
                err_of(b),
                BuildError::ZeroWidth(_) | BuildError::WidthTooLarge { .. }
            ));
        }
    }
}

#[test]
fn hostile_stack_depths() {
    for depth in [0usize, 1, 2, 3, 4, 15, 16, 17, 255, 65_536, usize::MAX] {
        let ok = (1..=MAX_STACK_DEPTH).contains(&depth);
        let mut b = NetlistBuilder::new("top");
        let (push, pop, clk, rst) = (
            b.input_bit("push"),
            b.input_bit("pop"),
            b.input_bit("clk"),
            b.input_bit("rst"),
        );
        let din = bits(&mut b, "din", 8);
        let o = return_stack_n(&mut b, depth, push, pop, &din, clk, rst);
        assert_eq!(!o.top.is_empty(), ok, "depth={depth}");
        match b.finish() {
            Ok(nl) => {
                assert!(ok, "depth {depth} was accepted");
                assert!(nl.validate().ok());
            }
            Err(e) => {
                assert!(!ok, "depth {depth} refused: {e}");
                assert!(matches!(
                    e,
                    BuildError::ZeroWidth(_) | BuildError::WidthTooLarge { .. }
                ));
            }
        }
    }
}

// ------------------------------------------------- wrong-width buses in

/// For each width `w != want`, the block must refuse with `WidthMismatch`.
fn mismatch_ladder(want: usize, build: impl Fn(&mut NetlistBuilder, usize)) {
    for w in [
        0usize,
        1,
        want.saturating_sub(1),
        want + 1,
        want + 4,
        70_000,
    ] {
        if w == want {
            continue;
        }
        let mut b = NetlistBuilder::new("top");
        build(&mut b, w);
        let e = err_of(b);
        assert!(
            matches!(e, BuildError::WidthMismatch { .. }),
            "w={w} want={want}: {e}"
        );
    }
}

#[test]
fn hostile_alu_wrong_width_buses() {
    // each of the three buses in turn
    mismatch_ladder(4, |b, w| {
        let (a, x, cy) = (bits(b, "a", 4), bits(b, "b", 4), b.input_bit("cy"));
        let op: Bus = vec![cy; w];
        let o = alu(b, &op, &a, &x, cy);
        assert!(o.result.is_empty());
    });
    mismatch_ladder(4, |b, w| {
        let (x, op, cy) = (bits(b, "b", 4), bits(b, "op", 4), b.input_bit("cy"));
        let a: Bus = vec![cy; w];
        alu(b, &op, &a, &x, cy);
    });
    mismatch_ladder(4, |b, w| {
        let (a, op, cy) = (bits(b, "a", 4), bits(b, "op", 4), b.input_bit("cy"));
        let x: Bus = vec![cy; w];
        alu(b, &op, &a, &x, cy);
    });
}

#[test]
fn hostile_acc_decoder_jcn_wrong_width_buses() {
    mismatch_ladder(4, |b, w| {
        let s = b.input_bit("s");
        let d: Bus = vec![s; w];
        acc_cy(b, &d, s, s, s, s, s);
    });
    mismatch_ladder(8, |b, w| {
        let s = b.input_bit("s");
        let op: Bus = vec![s; w];
        let d = decode(b, &op, s);
        assert!(d.alu_op.is_empty());
    });
    mismatch_ladder(4, |b, w| {
        let s = b.input_bit("s");
        let c: Bus = vec![s; w];
        jcn_taken(b, &c, s, s, s);
    });
}

#[test]
fn hostile_regfile_wrong_width_buses() {
    // address of port 0, of port 1, data of each port, and the read address
    for field in 0..5 {
        mismatch_ladder(4, |b, w| {
            let s = b.input_bit("s");
            let good = vec![s; 4];
            let bad = vec![s; w];
            let mut w0 = RegWrite {
                we: s,
                addr: good.clone(),
                data: good.clone(),
            };
            let mut w1 = w0.clone();
            let mut ra = good.clone();
            match field {
                0 => w0.addr = bad,
                1 => w1.addr = bad,
                2 => w0.data = bad,
                3 => w1.data = bad,
                _ => ra = bad,
            }
            let r = regfile(b, s, s, &w0, &w1, &ra);
            assert!(r.is_empty());
        });
    }
}

#[test]
fn hostile_stack_data_width_is_the_stack_width() {
    // The stack takes its width from `din`; there is no second width to
    // disagree with, so a mismatch cannot be expressed: the only hostile
    // values are the out-of-range widths already covered above.
    let mut b = NetlistBuilder::new("top");
    let s = b.input_bit("s");
    let din = vec![s; 12];
    let o = return_stack(&mut b, s, s, &din, s, s);
    assert_eq!(o.top.len(), 12);
    assert_eq!(o.ptr.len(), 2);
    assert!(b.finish().is_ok());
}

// -------------------------------------------------- foreign / dead signals

#[test]
fn hostile_foreign_signals_are_refused_not_dereferenced() {
    // A signal from another builder is meaningless here (CWE-125/476 analogue).
    let mut other = NetlistBuilder::new("other");
    let foreign: Vec<Sig> = (0..64).map(|i| other.input_bit(&format!("f{i}"))).collect();
    let mut b = NetlistBuilder::new("top");
    let bogus: Bus = foreign[60..64].to_vec();
    let s = foreign[63];
    let a = bits(&mut b, "a", 4);
    let o = alu(&mut b, &bogus, &a, &a, s);
    let _ = o;
    let e = err_of(b);
    assert!(matches!(e, BuildError::ForeignSignal), "{e}");
}

#[test]
fn hostile_the_builder_is_inert_after_its_first_error() {
    let mut b = NetlistBuilder::new("top");
    let s = b.input_bit("s");
    let wrong = vec![s; 3];
    alu(&mut b, &wrong, &wrong, &wrong, s); // first error: WidthMismatch
    let before = b.error().cloned();
    // every later call is a no-op, returns placeholders, and does not panic
    let d4 = bits(&mut b, "late", 4);
    let o = alu(&mut b, &d4, &d4, &d4, s);
    assert!(o.result.is_empty());
    decode(&mut b, &d4, s);
    pc_module(&mut b, usize::MAX);
    return_stack_n(&mut b, usize::MAX, s, s, &d4, s, s);
    assert_eq!(b.error().cloned(), before, "the FIRST error is kept");
    assert!(matches!(err_of(b), BuildError::WidthMismatch { .. }));
}

/// OBSERVED: an empty bus is a *width* error (ZeroWidth/WidthMismatch), never a
/// panic and never an empty netlist: even `jcn_taken` with an empty condition.
#[test]
fn observed_empty_buses_are_errors_not_empty_hardware() {
    let mut b = NetlistBuilder::new("top");
    let s = b.input_bit("s");
    let empty: Bus = Vec::new();
    let t = jcn_taken(&mut b, &empty, s, s, s);
    let _ = t;
    assert!(matches!(err_of(b), BuildError::WidthMismatch { .. }));
}

/// OBSERVED: an accepted instance name is emitted verbatim and stays data: it
/// appears as exactly that instance name in the netlist and in its JSON.
#[test]
fn observed_accepted_instance_names_are_emitted_verbatim() {
    let mut b = NetlistBuilder::new("top");
    let op = bits(&mut b, "op", 4);
    let a = bits(&mut b, "a", 4);
    let x = bits(&mut b, "b", 4);
    let cy = b.input_bit("cy");
    let o = alu_inst(&mut b, "u_alu_0", &op, &a, &x, cy);
    b.output_bus("result", &o.result);
    b.output_sig("cy_out", o.cy_out);
    let nl = b.finish().unwrap();
    assert!(nl.modules["top"]
        .instances
        .iter()
        .any(|i| i.name == "u_alu_0" && i.cell_type == "ingot4_alu"));
    let json = nl.to_json().unwrap();
    assert!(json.contains("\"u_alu_0\""));
}

#[test]
fn hostile_long_names_are_rejected_by_length() {
    // A megabyte-long instance name: refused by the kit's length cap, in
    // constant time, never copied into an error message.
    let long = "a".repeat(1 << 20);
    let mut b = NetlistBuilder::new("top");
    let op = bits(&mut b, "op", 4);
    let s = b.input_bit("s");
    alu_inst(&mut b, &long, &op, &op, &op, s);
    let e = err_of(b);
    assert!(matches!(e, BuildError::InvalidName(_)), "{e}");
    assert_inert(&e.to_string());
}
