//! Spec 1.5 as executable checks: the `q_eff` table row by row, every cell
//! function, the two-pass R/S evaluation, and a step-by-step comparison of
//! the section 2.2 counter against an integer model.

mod common;
use common::*;
use hnl_flat::*;

fn bits(v: u32, n: usize) -> Vec<bool> {
    (0..n).map(|i| v >> i & 1 == 1).collect()
}

// ------------------------------------------------------------ q_eff ----

/// Inputs clk(2) r(3) s(4) d(5); one DFF_RS (Q id 6); output q = 6.
const RS: &[u8] =
    b"hnlf 1 rs 4 4 1 1 1 0 0\ni clk 1\ni r 1\ni s 1\ni d 1\no q 1 6\nf DFF_RS 5 2 3 4\nend\n";

#[test]
fn q_eff_table_row_by_row() {
    let net = ok(RS);
    // (R, S, stored Q) -> q_eff, exactly the table of spec 1.5.
    let table = [
        (true, false, false, false),
        (true, false, true, false),
        (true, true, false, false),
        (true, true, true, false),
        (false, true, false, true),
        (false, true, true, true),
        (false, false, false, false),
        (false, false, true, true),
    ];
    for (r, s, q, want) in table {
        let mut m = Machine::new(&net).unwrap();
        m.set_state(&[q]);
        // clk, r, s, d  (d = !q so a plain edge would flip the flop)
        let u = [false, r, s, !q];
        assert_eq!(m.outputs(&u), [want], "R={r} S={s} Q={q}");
    }
}

#[test]
fn rising_edge_samples_with_reset_beating_set_beating_d() {
    let net = ok(RS);
    for d in [false, true] {
        for q in [false, true] {
            for (r, s) in [(false, false), (false, true), (true, false), (true, true)] {
                let mut m = Machine::new(&net).unwrap();
                m.set_state(&[q]);
                m.step(&[true, r, s, d]);
                let want = if r {
                    false
                } else if s {
                    true
                } else {
                    d
                };
                assert_eq!(m.state(), [want], "d={d} q={q} r={r} s={s}");
            }
        }
    }
}

#[test]
fn the_asynchronous_effect_persists_after_r_and_s_fall() {
    let net = ok(RS);
    let mut m = Machine::new(&net).unwrap();
    m.set_state(&[true]);
    // Assert reset with d = 1: the flop clears (and stays cleared).
    m.step(&[false, true, false, true]);
    assert_eq!(m.state(), [false]);
    // Reset released, d = 0: still 0, and outputs read the stored 0.
    assert_eq!(m.outputs(&[false, false, false, false]), [false]);
    // Set asserted: stored state follows it immediately (before any edge).
    assert_eq!(m.outputs(&[false, false, true, false]), [true]);
}

#[test]
fn step_returns_outputs_after_the_async_update_and_before_the_edge() {
    let net = ok(RS);
    let mut m = Machine::new(&net).unwrap();
    m.set_state(&[false]);
    // S asserted: observed output is 1 (q_eff), state after the edge is 1.
    assert_eq!(m.step(&[true, false, true, false]), [true]);
    assert_eq!(m.state(), [true]);
    // Plain edge with d = 0 and no R/S: observed output is the *old* 1.
    assert_eq!(m.step(&[true, false, false, false]), [true]);
    assert_eq!(m.state(), [false]);
}

#[test]
fn dff_r_and_dff_s_treat_the_missing_pin_as_zero() {
    // DFF_R: S = 0 always.
    let r = ok(b"hnlf 1 t 3 3 1 1 1 0 0\ni clk 1\ni r 1\ni d 1\no q 1 5\nf DFF_R 4 2 3\nend\n");
    let mut m = Machine::new(&r).unwrap();
    m.set_state(&[true]);
    assert_eq!(m.outputs(&[false, true, false]), [false]);
    assert_eq!(m.outputs(&[false, false, false]), [true]);
    // DFF_S: R = 0 always.
    let s = ok(b"hnlf 1 t 3 3 1 1 1 0 0\ni clk 1\ni s 1\ni d 1\no q 1 5\nf DFF_S 4 2 3\nend\n");
    let mut m = Machine::new(&s).unwrap();
    m.set_state(&[false]);
    assert_eq!(m.outputs(&[false, true, false]), [true]);
    assert_eq!(m.outputs(&[false, false, false]), [false]);
    // DFF: neither.
    let p = ok(b"hnlf 1 t 2 2 1 1 1 0 0\ni clk 1\ni d 1\no q 1 4\nf DFF 3 2\nend\n");
    let mut m = Machine::new(&p).unwrap();
    m.set_state(&[true]);
    assert_eq!(m.outputs(&[false, false]), [true]);
    m.step(&[true, false]);
    assert_eq!(m.state(), [false]);
}

#[test]
fn reset_through_a_cell_uses_one_pass() {
    // Tiny Tapeout shape: R = NOT rst_n. ids: 2 clk 3 rst_n 4 d; Q 5; NOT 6.
    let net = ok(b"hnlf 1 tt 3 3 1 1 1 1 0\ni clk 1\ni rst_n 1\ni d 1\no q 1 5\nf DFF_R 4 2 6\nc NOT 3\nend\n");
    let mut m = Machine::new(&net).unwrap();
    m.set_state(&[true]);
    // rst_n = 0 -> R = 1 -> q_eff = 0
    assert_eq!(m.outputs(&[false, false, true]), [false]);
    // rst_n = 1 -> R = 0 -> stored value
    assert_eq!(m.outputs(&[false, true, true]), [true]);
}

#[test]
fn the_clock_bit_of_u_is_ignored() {
    let net = ok(COUNTER);
    let mut a = Machine::new(&net).unwrap();
    let mut b = Machine::new(&net).unwrap();
    for en in [true, false, true, true] {
        let oa = a.step(&[false, false, en]);
        let ob = b.step(&[true, false, en]);
        assert_eq!(oa, ob);
    }
    assert_eq!(a.state(), b.state());
}

#[test]
fn power_up_is_the_models_own_convention_zero() {
    let net = ok(COUNTER);
    let m = Machine::new(&net).unwrap();
    assert_eq!(m.state(), [false, false]);
    // set_state tolerates short and long vectors without panicking.
    let mut m = Machine::new(&net).unwrap();
    m.set_state(&[true]);
    assert_eq!(m.state(), [true, false]);
    m.set_state(&[true, true, true, true]);
    assert_eq!(m.state(), [true, true]);
}

#[test]
fn machine_refuses_an_invalid_value() {
    let mut bad = ok(COUNTER);
    bad.cells[0].ins = vec![9, 4]; // forward read
    assert_eq!(
        Machine::new(&bad).err().unwrap().kind,
        ErrorKind::ForwardRead
    );
}

// ------------------------------------------------------------- cells ---

/// The function of each kind, written independently (with integer popcounts
/// instead of the crate's iterators).
fn reference(kind: CellKind, ins: &[bool]) -> bool {
    let ones = ins.iter().filter(|&&b| b).count();
    let n = ins.len();
    use CellKind::*;
    match kind {
        Buf => ones == 1,
        Not => ones == 0,
        And2 | And3 | And4 => ones == n,
        Or2 | Or3 | Or4 => ones > 0,
        Nand2 | Nand3 | Nand4 => ones != n,
        Nor2 | Nor3 | Nor4 => ones == 0,
        Xor2 | Xor3 => ones % 2 == 1,
        Xnor2 | Xnor3 => ones % 2 == 0,
        Mux2 => {
            // A B S: S ? B : A
            if ins[2] {
                ins[1]
            } else {
                ins[0]
            }
        }
    }
}

#[test]
fn every_cell_kind_matches_its_truth_table_exhaustively() {
    for kind in CellKind::ALL {
        let a = kind.arity();
        // inputs 2..2+a, one cell id 2+a, output reads it
        let ids: String = (0..a).map(|i| format!(" {}", 2 + i)).collect();
        let text = format!(
            "hnlf 1 t 1 {a} 1 1 0 1 0\ni x {a}\no y 1 {}\nc {}{ids}\nend\n",
            2 + a,
            kind.name()
        );
        let net = ok(text.as_bytes());
        let m = Machine::new(&net).unwrap();
        for v in 0..(1u32 << a) {
            let ins = bits(v, a);
            assert_eq!(
                m.outputs(&ins),
                [reference(kind, &ins)],
                "{} {ins:?}",
                kind.name()
            );
            assert_eq!(kind.eval(&ins), Some(reference(kind, &ins)));
            // Any other length is refused, not a panic.
            assert_eq!(kind.eval(&[]), None);
            assert_eq!(kind.eval(&[true; 5]), None);
            assert_eq!(kind.eval(&vec![true; a + 1]), None);
            if a > 1 {
                assert_eq!(kind.eval(&ins[..a - 1]), None);
            }
        }
    }
}

#[test]
fn mux_pin_order_is_a_b_s() {
    let net = ok(b"hnlf 1 m 3 3 1 1 0 1 0\ni a 1\ni b 1\ni s 1\no y 1 5\nc MUX2 2 3 4\nend\n");
    let m = Machine::new(&net).unwrap();
    // a=1 b=0: S=0 selects A, S=1 selects B.
    assert_eq!(m.outputs(&[true, false, false]), [true]);
    assert_eq!(m.outputs(&[true, false, true]), [false]);
}

#[test]
fn constants_and_unclocked_designs_evaluate() {
    let net = ok(b"hnlf 1 c 1 1 1 3 0 0 0\ni a 1\no y 3 0 1 2\nend\n");
    let m = Machine::new(&net).unwrap();
    assert_eq!(m.outputs(&[false]), [false, true, false]);
    assert_eq!(m.outputs(&[true]), [false, true, true]);
}

#[test]
fn cell_kind_and_flop_kind_tables_round_trip() {
    for k in CellKind::ALL {
        assert_eq!(CellKind::from_name(k.name().as_bytes()), Some(k));
        assert_eq!(
            CellKind::from_name(k.name().to_lowercase().as_bytes()),
            None
        );
    }
    for k in FlopKind::ALL {
        assert_eq!(FlopKind::from_name(k.name().as_bytes()), Some(k));
        assert_eq!(
            k.arity(),
            2 + usize::from(k.has_r()) + usize::from(k.has_s())
        );
    }
    assert_eq!(FlopKind::from_name(b"DFF_SR"), None);
}

// ----------------------------------------------------------- counter ---

#[test]
fn the_section_2_2_counter_steps_like_an_integer_counter() {
    let net = ok(COUNTER);
    let mut m = Machine::new(&net).unwrap();
    let mut model: u32 = 0;
    let mut rng = Rng::new(2024);
    for cycle in 0..500 {
        let rst = rng.chance(1, 8);
        let en = rng.chance(2, 3);
        let u = [false, rst, en]; // clk, rst, en
                                  // Outputs under q_eff: reset forces 0 immediately.
        let observed = if rst { 0 } else { model };
        let out = m.step(&u);
        assert_eq!(out, bits(observed, 2), "cycle {cycle} outputs");
        model = if rst { 0 } else { (model + u32::from(en)) & 3 };
        assert_eq!(m.state(), bits(model, 2), "cycle {cycle} state");
    }
}

#[test]
fn the_counter_counts_and_wraps() {
    let net = ok(COUNTER);
    let mut m = Machine::new(&net).unwrap();
    let mut seen = Vec::new();
    for _ in 0..6 {
        seen.push(m.step(&[false, false, true]));
    }
    // outputs are the pre-edge state: 0 1 2 3 0 1
    let as_int: Vec<u32> = seen
        .iter()
        .map(|o| u32::from(o[0]) | u32::from(o[1]) << 1)
        .collect();
    assert_eq!(as_int, [0, 1, 2, 3, 0, 1]);
    // enable low holds the value
    let before = m.state().to_vec();
    m.step(&[false, false, false]);
    assert_eq!(m.state(), before.as_slice());
    // reset clears even with en high
    m.step(&[false, true, true]);
    assert_eq!(m.state(), [false, false]);
}
