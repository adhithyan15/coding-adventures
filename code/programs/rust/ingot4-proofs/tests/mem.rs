//! The return stack (`W = 8` and `W = 12`) and the 16 x 4 register file as `step-equiv` claims
//! (VER18 5.2), each with a scaled sibling (stack `W = 3`, register file 4 x 1) small enough to
//! enumerate against a separately written native form. The reset input is an ordinary input of
//! each claim; no `inv` or `reset` claim is cited and none is established here.

mod common;
use common::*;

use hnl_aig::import;
use hnl_flat::FlatNetlist;
use hw_proof::enumerate::enumerate;
use hw_proof::receipt::{Collapsed, ControlKind, Method, RowVerdict};
use hw_proof::{rung_of, Claim, Code, Failure, NativeIo, Rung};
use ingot4_proofs::regs_spec::{regs_native, RegsLayout, RegsSpec};
use ingot4_proofs::stack_spec::{stack_native, StackLayout, StackSpec};
use ingot4_proofs::{
    limits, regs4x1_claim, regs_claim, stack12_claim, stack3_claim, stack8_claim, Blocks, Specs,
};

fn blocks() -> Blocks {
    Blocks::build().expect("the blocks build")
}

fn bits(x: u64, n: usize) -> Vec<bool> {
    (0..n).map(|k| (x >> k) & 1 == 1).collect()
}

// ----------------------------------------------------------------- rows --

#[test]
fn the_memory_rows_have_the_rungs_the_input_size_allows() {
    let g = ingot4_proofs::generate(&blocks(), &Specs::default()).expect("every gate passes");
    let by_id = |id: &str| {
        g.reports
            .iter()
            .find(|r| r.rows[0].id == format!("{id}/miter"))
            .unwrap_or_else(|| panic!("no report for {id}"))
    };
    // (id, rows, groups compared, exhaustive cases)
    for (id, rows, groups, cases) in [
        ("gate/ingot4/stack-w8", 1, 3, None),
        ("gate/ingot4/stack-w12", 1, 3, None),
        ("gate/ingot4/stack-w3-scaled", 2, 3, Some(1u64 << 17)),
        ("gate/ingot4/regfile-16x4", 1, 2, None),
        ("gate/ingot4/regfile-4x1-scaled", 2, 2, Some(1 << 15)),
    ] {
        let r = by_id(id);
        assert_eq!(r.rows.len(), rows, "{id}");
        let miter = &r.rows[0];
        assert_eq!(
            (miter.method, miter.verdict),
            (Method::SatDrat, RowVerdict::Unsat)
        );
        assert_eq!(rung_of(miter), Rung::Checked, "{id}");
        assert_eq!(miter.control, ControlKind::Sat);
        assert_eq!(
            miter.collapsed,
            Collapsed::No,
            "{id}: the miter must not fold"
        );
        assert_eq!(
            miter.conj_controls,
            Some((groups, groups)),
            "{id}: one control per compared group"
        );
        assert!(
            miter.inv.is_none() && miter.reset.is_none() && miter.env.is_none(),
            "{id}: no inv, reset or env"
        );
        if let Some(cases) = cases {
            let e = &r.rows[1];
            assert_eq!(e.id, format!("{id}/exhaustive"));
            assert_eq!(rung_of(e), Rung::Exhaustive, "{id}");
            assert_eq!((e.domain.as_str(), e.cases), ("full", Some(cases)), "{id}");
        }
    }
}

// ---------------------------------------------------------------- ports --

type PortList = Vec<(String, usize)>;

fn ports(n: &FlatNetlist) -> (PortList, PortList) {
    (
        n.inputs
            .iter()
            .map(|p| (p.name.clone(), p.width as usize))
            .collect(),
        n.outputs
            .iter()
            .map(|p| (p.name.clone(), p.bits.len()))
            .collect(),
    )
}

fn v(a: &[(&str, usize)]) -> PortList {
    a.iter().map(|(n, w)| (n.to_string(), *w)).collect()
}

#[test]
fn the_new_netlists_have_exactly_the_ports_the_specifications_read() {
    let b = blocks();
    for (net, w) in [(&b.stack8, 8), (&b.stack12, 12), (&b.stack3, 3)] {
        assert_eq!(
            ports(net),
            (
                v(&[("push", 1), ("pop", 1), ("din", w), ("clk", 1), ("rst", 1)]),
                v(&[("top", w), ("ptr", 2)])
            ),
            "W = {w}"
        );
        assert_eq!(net.top, format!("stack_d3_w{w}"));
        assert_eq!(net.flops.len(), 3 * w + 2);
    }
    for (net, a, w) in [(&b.regs, 4, 4), (&b.regs4x1, 2, 1)] {
        assert_eq!(
            ports(net),
            (
                v(&[
                    ("clk", 1),
                    ("rst", 1),
                    ("we0", 1),
                    ("waddr0", a),
                    ("wdata0", w),
                    ("we1", 1),
                    ("waddr1", a),
                    ("wdata1", w),
                    ("raddr0", a)
                ]),
                v(&[("rdata0", w)])
            )
        );
        assert_eq!(net.flops.len(), (1 << a) * w);
    }
    assert_eq!(b.regs.top, "regfile_16x4_r1w2");
    assert_eq!(b.regs4x1.top, "regfile_4x1_r1w2");
}

// ------------------------------------------------------------ flop order --

/// The ids of the symbols named `names`, in that order; they must be one run of consecutive ids
/// (the flops are the ids `Q0 .. Q0 + F`), so flop `k` is `names[k]`.
fn flop_ids(net: &FlatNetlist, names: &[String]) -> Vec<u32> {
    // The pointer flops carry the symbol `ptr[b]` (they drive the `ptr` output); every other
    // flop is a one-bit wire named `<reg>_q_<bit>`.
    let sym = |n: &str| match n.strip_prefix("sp_") {
        Some(b) => ("ptr".to_string(), b.parse::<u32>().unwrap()),
        None => (n.to_string(), 0),
    };
    names
        .iter()
        .map(|n| {
            let (name, bit) = sym(n);
            net.symbols
                .iter()
                .find(|s| s.name == name && s.bit == bit)
                .unwrap_or_else(|| panic!("no symbol {n}"))
                .id
        })
        .collect()
}

fn assert_flop_order(net: &FlatNetlist, names: &[String]) {
    let ids = flop_ids(net, names);
    assert_eq!(ids.len(), net.flops.len());
    for pair in ids.windows(2) {
        assert_eq!(pair[1], pair[0] + 1, "{names:?}: not the flops in order");
    }
}

#[test]
fn the_flop_order_the_specifications_assume_is_the_netlists() {
    let b = blocks();
    for (net, w) in [(&b.stack8, 8), (&b.stack12, 12), (&b.stack3, 3)] {
        assert_flop_order(net, &StackLayout::new(w).names());
    }
    assert_flop_order(&b.regs, &RegsLayout::new(16, 4).names());
    assert_flop_order(&b.regs4x1, &RegsLayout::new(4, 1).names());
    // The order is by name bytes, not numeric: entry bits 10 and 11 sit before bit 2 at W = 12,
    // and R10 .. R15 sit before R1.
    let names = StackLayout::new(12).names();
    let at = |n: &str| names.iter().position(|x| x == n).unwrap();
    assert!(at("e0_q_10") < at("e0_q_2") && at("e0_q_11") < at("e0_q_2"));
    assert!(at("e2_q_11") < at("sp_0") && at("sp_0") < at("sp_1"));
    let names = RegsLayout::new(16, 4).names();
    let at = |n: &str| names.iter().position(|x| x == n).unwrap();
    assert!(at("r0_q_3") < at("r10_q_0") && at("r15_q_3") < at("r1_q_0"));
    assert_eq!(names.len(), 64);
}

/// Swap flops `i` and `j` of a netlist: the same cells, two state bits changing places.
fn swapped(net: &FlatNetlist, i: usize, j: usize) -> FlatNetlist {
    let mut n = net.clone();
    n.flops.swap(i, j);
    n
}

#[test]
fn a_netlist_with_two_flops_swapped_fails_every_memory_claim() {
    let b = blocks();
    let s = Specs::default();
    let layout8 = StackLayout::new(8);
    // Two bits of one entry, and the first bit of two different entries.
    let first = |l: &StackLayout, f| l.owner.iter().position(|&x| x == f).unwrap();
    use ingot4_proofs::stack_spec::Field;
    for (i, j) in [
        (
            first(&layout8, Field::Entry(0, 0)),
            first(&layout8, Field::Entry(0, 1)),
        ),
        (
            first(&layout8, Field::Entry(0, 0)),
            first(&layout8, Field::Entry(1, 0)),
        ),
        (
            first(&layout8, Field::Ptr(0)),
            first(&layout8, Field::Ptr(1)),
        ),
    ] {
        let e = hw_proof::prove(
            &stack8_claim(&s.stack8),
            &swapped(&b.stack8, i, j),
            &limits(),
        )
        .unwrap_err();
        assert!(
            matches!(e, Failure::Counterexample(_)),
            "stack {i} {j}: {e}"
        );
    }
    // The first two flops of the register file are two bits of R0; so are r10's neighbours.
    for (i, j) in [(0, 1), (3, 4), (0, 63)] {
        let e =
            hw_proof::prove(&regs_claim(&s.regs), &swapped(&b.regs, i, j), &limits()).unwrap_err();
        assert!(matches!(e, Failure::Counterexample(_)), "regs {i} {j}: {e}");
    }
}

#[test]
fn the_small_netlists_equal_their_models_exhaustively() {
    let b = blocks();
    assert!(matches_step_model(&b.stack3, &stack_model(3)));
    assert!(matches_step_model(&b.regs4x1, &regs_model(4, 1)));
}

// ------------------------------------------------------------- sabotage --

fn all_caught(s: &Sweep, at_least: usize) {
    assert!(s.total >= at_least, "swept only {}", s.total);
    assert_eq!(s.caught, s.total, "{s:?}");
    assert_eq!(s.equivalent, 0, "{s:?}");
}

/// Every mutant but one is caught. The one the engine accepts is **equivalent**, and each of
/// the three widths has exactly it: `Stuck { cell: 2 W + 2, value: true }`, the `NOT sp0` gate
/// of `at_last = (sp == 2)`, that is `sp1 & !sp0`. Forcing it to 1 turns `at_last` into `sp1`,
/// which differs only at the pointer value 3, and there the incremented pointer is 0 either way
/// (`3 + 1` wraps in two bits, and the "corrected" value is 0): redundant logic that exists to
/// make a pointer of depth 3 count modulo 3. The scaled stack (W = 3) is enumerated, so for it
/// "equivalent" is established by exhaustive evaluation; for W = 8 and 12 the accepted
/// miter, a DRAT-checked UNSAT, is the argument, and the 4096-point sample agrees.
fn all_but_the_redundant_gate(s: &Sweep, w: usize, at_least: usize) {
    assert!(s.total >= at_least, "swept only {}", s.total);
    assert_eq!(s.caught + 1, s.total, "{s:?}");
    assert_eq!(
        s.accepted,
        vec![format!("Stuck {{ cell: {}, value: true }}", 2 * w + 2)],
        "{s:?}"
    );
    let net = match w {
        8 => blocks().stack8,
        12 => blocks().stack12,
        _ => blocks().stack3,
    };
    // The cell really is `NOT` of the pointer's bit 0 (a symbol of the netlist).
    let ptr0 = net
        .symbols
        .iter()
        .find(|x| x.name == "ptr" && x.bit == 0)
        .unwrap()
        .id;
    let cell = &net.cells[2 * w + 2];
    assert_eq!(
        (format!("{:?}", cell.kind).as_str(), cell.ins.clone()),
        ("Not", vec![ptr0])
    );
}

#[test]
fn every_single_gate_edit_of_the_stack_w8_is_caught() {
    let s = sweep_step(
        || stack8_claim(&SP8),
        &blocks().stack8,
        &stack_model(8),
        false,
    );
    println!("stack8: {s:?}");
    all_but_the_redundant_gate(&s, 8, 200);
}

#[test]
fn every_single_gate_edit_of_the_stack_w12_is_caught() {
    let s = sweep_step(
        || stack12_claim(&SP12),
        &blocks().stack12,
        &stack_model(12),
        false,
    );
    println!("stack12: {s:?}");
    all_but_the_redundant_gate(&s, 12, 200);
}

#[test]
fn every_single_gate_edit_of_the_scaled_stack_is_caught() {
    let s = sweep_step(
        || stack3_claim(&SP3),
        &blocks().stack3,
        &stack_model(3),
        true,
    );
    println!("stack3: {s:?}");
    all_but_the_redundant_gate(&s, 3, 100);
}

#[test]
fn every_single_gate_edit_of_the_register_file_is_caught() {
    let s = sweep_step(
        || regs_claim(&RS16),
        &blocks().regs,
        &regs_model(16, 4),
        false,
    );
    println!("regs: {s:?}");
    all_caught(&s, 1000);
}

#[test]
fn every_single_gate_edit_of_the_scaled_register_file_is_caught() {
    let s = sweep_step(
        || regs4x1_claim(&RS4),
        &blocks().regs4x1,
        &regs_model(4, 1),
        true,
    );
    println!("regs4x1: {s:?}");
    all_caught(&s, 100);
}

static SP8: StackSpec = StackSpec {
    w: 8,
    pop_beats_push: false,
    top_is_slot_ptr: false,
};
static SP12: StackSpec = StackSpec {
    w: 12,
    pop_beats_push: false,
    top_is_slot_ptr: false,
};
static SP3: StackSpec = StackSpec {
    w: 3,
    pop_beats_push: false,
    top_is_slot_ptr: false,
};
static RS16: RegsSpec = RegsSpec {
    regs: 16,
    width: 4,
    port0_wins: false,
};
static RS4: RegsSpec = RegsSpec {
    regs: 4,
    width: 1,
    port0_wins: false,
};

// -------------------------------------------------------- wrong specs --

fn wrong_stack(w: usize, pop_beats_push: bool, top_is_slot_ptr: bool) -> StackSpec {
    StackSpec {
        w,
        pop_beats_push,
        top_is_slot_ptr,
    }
}

#[test]
fn a_stack_where_pop_beats_push_is_caught_by_sat_and_by_enumeration_and_they_agree() {
    let b = blocks();
    let wrong = wrong_stack(8, true, false);
    let claim = Claim::step("gate/ingot4/stack-w8-wrong", "wrong", &wrong);
    let Err(Failure::Counterexample(c)) = hw_proof::prove(&claim, &b.stack8, &limits()) else {
        panic!("the wrong specification was accepted");
    };
    // The priorities differ only when both are asserted (and rst = 0).
    let i = pattern(&c.i);
    assert_eq!(
        (i & 3, (i >> 10) & 1),
        (3, 0),
        "push = pop = 1, rst = 0: {c:?}"
    );
    assert_eq!(c.groups, vec!["next-state".to_string()]);
    // At the scaled width the same wrong specification fails on exactly those patterns:
    // push = pop = 1, rst = 0, any din (2^3) and any state (2^11).
    let w3 = wrong_stack(3, true, false);
    let claim = Claim::step("gate/ingot4/stack-w3-wrong", "wrong", &w3);
    let cut = import(&blocks().stack3).unwrap();
    let probe = 3 | (5 << 2) | (0x52B_u64 << 6);
    let r = enumerate(&claim, &cut, 24, None, Some(probe)).unwrap();
    assert_eq!(r.probe_failing, Some(true));
    assert_eq!(r.failing, 8 * 2048);
}

#[test]
fn a_stack_that_pops_slot_ptr_is_caught_in_the_top_output_only() {
    let b = blocks();
    // The enumeration at the scaled width sees it too, in the `top` output (the probe is a
    // push-free, pop-free clock from a state where slots p and p - 1 differ).
    let w3 = wrong_stack(3, false, true);
    let claim = Claim::step("gate/ingot4/stack-w3-wrong-top", "wrong", &w3);
    let cut = import(&b.stack3).unwrap();
    // inputs 0 (6 bits); state: e0 = 1, e1 = 2, e2 = 3, p = 1 (flop order: e0 e1 e2 sp)
    let state = 1 | (2 << 3) | (3 << 6) | (1 << 9);
    let r = enumerate(&claim, &cut, 24, None, Some(state << 6)).unwrap();
    assert_eq!(r.probe_failing, Some(true));

    for (w, net) in [(8, &b.stack8), (12, &b.stack12)] {
        let wrong = wrong_stack(w, false, true);
        let claim = Claim::step("gate/ingot4/stack-wrong", "wrong", &wrong);
        let Err(Failure::Counterexample(c)) = hw_proof::prove(&claim, net, &limits()) else {
            panic!("W = {w}: the wrong specification was accepted");
        };
        assert_eq!(c.groups, vec!["top".to_string()], "W = {w}");
    }
}

#[test]
fn a_register_file_where_port_0_wins_is_caught_by_sat_and_by_enumeration_and_they_agree() {
    let b = blocks();
    let wrong = RegsSpec {
        regs: 16,
        width: 4,
        port0_wins: true,
    };
    let claim = Claim::step("gate/ingot4/regfile-wrong", "wrong", &wrong);
    let Err(Failure::Counterexample(c)) = hw_proof::prove(&claim, &b.regs, &limits()) else {
        panic!("the wrong specification was accepted");
    };
    // AIG inputs: rst, we0, waddr0[4], wdata0[4], we1, waddr1[4], wdata1[4], raddr0[4].
    let i = pattern(&c.i);
    let f = |at: usize, n: usize| (i >> at) & ((1 << n) - 1);
    assert_eq!(
        (f(0, 1), f(1, 1), f(10, 1)),
        (0, 1, 1),
        "rst = 0, we0 = we1 = 1: {c:?}"
    );
    assert_eq!(f(2, 4), f(11, 4), "the same register: {c:?}");
    assert_ne!(f(6, 4), f(15, 4), "different data: {c:?}");
    assert_eq!(c.groups, vec!["next-state".to_string()]);
    // At 4 x 1 the same wrong specification fails on exactly the conflicting writes:
    // rst = 0, we0 = we1 = 1, equal addresses (4), different data (2 * 2 - 2), raddr (4),
    // any state (2^4).
    let w4 = RegsSpec {
        regs: 4,
        width: 1,
        port0_wins: true,
    };
    let claim = Claim::step("gate/ingot4/regfile-4x1-wrong", "wrong", &w4);
    let cut = import(&blocks().regs4x1).unwrap();
    // rst 0, we0 1, waddr0 2, wdata0 1, we1 1, waddr1 2, wdata1 0, raddr 0, state 0.
    let probe = (1 << 1) | (2 << 2) | (1 << 4) | (1 << 5) | (2 << 6);
    let r = enumerate(&claim, &cut, 24, None, Some(probe)).unwrap();
    assert_eq!(r.probe_failing, Some(true));
    assert_eq!(r.failing, 4 * 2 * 4 * 16);
}

#[test]
fn a_wrong_native_form_is_hw08_and_two_forms_above_enum_bits_are_hw10() {
    let b = blocks();
    let claim = Claim::step("gate/ingot4/stack-native", "drift", &SP3).with_native(|io| {
        let mut o = stack_native(SP3)(io);
        o.next ^= 1;
        o
    });
    let e = hw_proof::prove(&claim, &b.stack3, &limits()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw08), "{e}");
    let claim = Claim::step("gate/ingot4/regs-native", "drift", &RS4).with_native(|io| {
        let mut o = regs_native(RS4)(io);
        o.outputs[0] ^= 1;
        o
    });
    let e = hw_proof::prove(&claim, &b.regs4x1, &limits()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw08), "{e}");
    // Two forms on the real blocks (37, 47 and 87 bits) are refused, not accepted unchecked.
    let claim = Claim::step("gate/ingot4/stack-two", "no", &SP8).with_native(stack_native(SP8));
    let e = hw_proof::prove(&claim, &b.stack8, &limits()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    let claim = Claim::step("gate/ingot4/regs-two", "no", &RS16).with_native(regs_native(RS16));
    let e = hw_proof::prove(&claim, &b.regs, &limits()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
}

#[test]
#[should_panic(expected = "outside 1..=16")]
fn a_stack_width_of_zero_is_refused() {
    let _ = StackSpec::new(0);
}

#[test]
#[should_panic(expected = "outside 1..=16")]
fn a_stack_native_form_too_wide_is_refused() {
    let _ = stack_native(wrong_stack(17, false, false));
}

#[test]
#[should_panic(expected = "outside 2/4/8/16")]
fn a_register_file_of_three_registers_is_refused() {
    let _ = RegsSpec::new(3, 2);
}

#[test]
#[should_panic(expected = "outside 2/4/8/16")]
fn a_register_file_that_is_too_wide_is_refused_when_evaluated() {
    let bad = RegsSpec {
        regs: 4,
        width: 5,
        port0_wins: false,
    };
    let _ = hw_proof::prove(&regs4x1_claim(&bad), &blocks().regs4x1, &limits());
}

// ------------------------------------------------- literal PF46 vectors --
//
// `stack_model` and `regs_model` are the specifications' own native forms, so agreeing with
// them shows the netlist equals the specification, not that the specification says what PF46
// says. These sequences are worked by hand from the spec text. Each cycle is run on the netlist
// (the AIG evaluator, the state carried from one clock to the next) and on the native form, and
// the two must also agree on every next state.

/// One stack clock: `(push, pop, din, rst)` and the `top`, `ptr` seen **before** the edge.
type StackCycle = (u64, u64, u64, u64, u64, u64);

fn run_stack(w: usize, net: &FlatNetlist, cycles: &[StackCycle]) {
    let native = stack_native(StackSpec::new(w));
    let n_s = 3 * w + 2;
    // Start from garbage (every flop 1) so that the first cycle is a real reset.
    let mut state = (1u64 << n_s) - 1;
    for (k, &(push, pop, din, rst, top, ptr)) in cycles.iter().enumerate() {
        let mut i = bits(push, 1);
        i.extend(bits(pop, 1));
        i.extend(bits(din, w));
        i.extend(bits(rst, 1));
        let (out, next) = step_eval(net, &i, &bits(state, n_s));
        assert_eq!(
            (out & ((1 << w) - 1), out >> w),
            (top, ptr),
            "W = {w}, cycle {k}: netlist outputs (top, ptr)"
        );
        let o = native(&NativeIo {
            inputs: vec![push, pop, din, 0, rst],
            state,
        });
        assert_eq!(
            (o.outputs[0], o.outputs[1], o.next),
            (top, ptr, next),
            "W = {w}, cycle {k}: native form"
        );
        state = next;
    }
}

/// PF46 section 5 by hand: slots s0 s1 s2, pointer p; push writes s[p] then p <- p + 1 mod 3;
/// pop does p <- p - 1 mod 3 then reads s[p]; a pop returns what the cycle's `top` shows.
fn stack_sequence(a: u64, b: u64, c: u64, d: u64, e: u64) -> Vec<StackCycle> {
    vec![
        // PF46 5: reset sets the pointer to 0 (and the kit clears the entries); outputs read the
        // reset state: top = s2 = 0, ptr = 0.
        (0, 0, 0, 1, 0, 0),
        // push a: writes s0, p = 1 (top shows s[p-1] = s2 = 0 before the edge).
        (1, 0, a, 0, 0, 0),
        (1, 0, b, 0, a, 1), // s1 = b, p = 2
        (1, 0, c, 0, b, 2), // s2 = c, p = 0
        // The fourth call overwrites the oldest address (PF46 5): s0 = d, p = 1.
        (1, 0, d, 0, c, 0),
        // Pops come back newest first: d, c, b, then d again (the wrap: a is gone).
        (0, 1, 0, 0, d, 1), // p = 0
        (0, 1, 0, 0, c, 0), // p = 2
        (0, 1, 0, 0, b, 2), // p = 1
        (0, 1, 0, 0, d, 1), // p = 0: wrapped
        // Push and pop together: push wins (kit header), s0 = e and p = 1.
        (1, 1, e, 0, c, 0),
        (0, 0, 0, 0, e, 1), // hold: nothing changes
        (0, 0, 1, 0, e, 1),
        // A reset beats a push in the same clock: the outputs read 0, the next state is 0.
        (1, 0, 0x55, 1, 0, 0),
        // After it the stack is empty again: popping an empty stack just wraps the pointer.
        (0, 1, 0, 0, 0, 0), // p = 0 -> 2
        (0, 1, 0, 0, 0, 2), // p = 1
        (0, 0, 0, 0, 0, 1),
    ]
}

#[test]
fn literal_pf46_vectors_for_the_return_stack_hold_for_the_native_form_and_the_netlist() {
    let b = blocks();
    run_stack(8, &b.stack8, &stack_sequence(0x11, 0x22, 0x33, 0x44, 0x77));
    // W = 12 uses bits 10 and 11, which sit out of order in the flops (HNLF 8).
    run_stack(
        12,
        &b.stack12,
        &stack_sequence(0xABC, 0x123, 0x800, 0x7FF, 0x401),
    );
    run_stack(3, &b.stack3, &stack_sequence(1, 2, 3, 5, 6));
}

#[test]
fn a_reset_clears_the_whole_stack() {
    // PF46 5: reset sets the stack pointer to 0; the kit also clears the entries. After three
    // pushes a reset clock gives next state 0, and the three pops then return 0.
    let b = blocks();
    let n_s = 3 * 8 + 2;
    let mut state = 0u64;
    for din in [0xAA, 0xBB, 0xCC] {
        let mut i = bits(1, 1);
        i.extend(bits(0, 1));
        i.extend(bits(din, 8));
        i.extend(bits(0, 1));
        state = step_eval(&b.stack8, &i, &bits(state, n_s)).1;
    }
    assert_ne!(state, 0);
    let mut i = bits(0, 2);
    i.extend(bits(0, 8));
    i.extend(bits(1, 1));
    assert_eq!(step_eval(&b.stack8, &i, &bits(state, n_s)), (0, 0));
}

/// One register-file clock: `(rst, we0, waddr0, wdata0, we1, waddr1, wdata1, raddr0)`, and the
/// `rdata0` seen before the edge.
type RegsCycle = (u64, u64, u64, u64, u64, u64, u64, u64, u64);

fn run_regs(net: &FlatNetlist, cycles: &[RegsCycle]) {
    let native = regs_native(RS16);
    let mut state = !0u64;
    for (k, &(rst, we0, wa0, wd0, we1, wa1, wd1, ra, rdata)) in cycles.iter().enumerate() {
        let mut i = bits(rst, 1);
        i.extend(bits(we0, 1));
        i.extend(bits(wa0, 4));
        i.extend(bits(wd0, 4));
        i.extend(bits(we1, 1));
        i.extend(bits(wa1, 4));
        i.extend(bits(wd1, 4));
        i.extend(bits(ra, 4));
        let (out, next) = step_eval(net, &i, &bits(state, 64));
        assert_eq!(out, rdata, "cycle {k}: netlist rdata0");
        let o = native(&NativeIo {
            inputs: vec![0, rst, we0, wa0, wd0, we1, wa1, wd1, ra],
            state,
        });
        assert_eq!(
            (o.outputs[0], o.next),
            (rdata, next),
            "cycle {k}: native form"
        );
        state = next;
    }
}

#[test]
fn literal_pf46_vectors_for_the_register_file_hold_for_the_native_form_and_the_netlist() {
    let b = blocks();
    let mut c: Vec<RegsCycle> = vec![
        // PF46 5: reset clears R0..R15; the read under reset sees 0 even from garbage state.
        (1, 0, 0, 0, 0, 0, 0, 5, 0),
        // PF46 6, XCH R5: ACC (0xA) goes into R5 through port 0.
        (0, 1, 5, 0xA, 0, 0, 0, 5, 0),
        (0, 0, 0, 0, 0, 0, 0, 5, 0xA), // LD R5 reads it back
        // PF46 6, FIM P3, D = 0x12: R6 <- D[7:4] = 1 (port 0) and R7 <- D[3:0] = 2 (port 1)
        // in one clock; pair P3 is (R6, R7).
        (0, 1, 6, 0x1, 1, 7, 0x2, 6, 0),
        (0, 0, 0, 0, 0, 0, 0, 6, 0x1),
        (0, 0, 0, 0, 0, 0, 0, 7, 0x2),
        // Write enable off keeps the registers, whatever the address and data say.
        (0, 0, 5, 0xF, 0, 7, 0xF, 5, 0xA),
        (0, 0, 0, 0, 0, 0, 0, 5, 0xA),
        (0, 0, 0, 0, 0, 0, 0, 7, 0x2),
        // One port off keeps its register: only port 1 writes R7.
        (0, 0, 6, 0xE, 1, 7, 0x9, 7, 0x2),
        (0, 0, 0, 0, 0, 0, 0, 6, 0x1),
        (0, 0, 0, 0, 0, 0, 0, 7, 0x9),
        // Both ports on the same register: port 1 wins (the kit's rule, regs.rs header; PF46
        // does not define it, and FIM never does it).
        (0, 1, 9, 0x3, 1, 9, 0x4, 9, 0),
        (0, 0, 0, 0, 0, 0, 0, 9, 0x4),
        // R10 .. R15 (the registers whose flops sort before R1's).
        (0, 1, 10, 0xB, 1, 15, 0xC, 10, 0),
        (0, 0, 0, 0, 0, 0, 0, 10, 0xB),
        (0, 0, 0, 0, 0, 0, 0, 15, 0xC),
        (0, 0, 0, 0, 0, 0, 0, 1, 0),
    ];
    // Fill every register with 0xF, two a clock (the pairs P0..P7), then reset.
    for p in 0..8u64 {
        c.push((
            0,
            1,
            2 * p,
            0xF,
            1,
            2 * p + 1,
            0xF,
            0,
            if p == 0 { 0 } else { 0xF },
        ));
    }
    for r in 0..16u64 {
        c.push((0, 0, 0, 0, 0, 0, 0, r, 0xF));
    }
    // PF46 5: reset clears all 64 bits, even in a clock that tries to write; the read under
    // reset is 0, and afterwards every register reads 0.
    c.push((1, 1, 3, 0x5, 1, 4, 0x6, 3, 0));
    for r in 0..16u64 {
        c.push((0, 0, 0, 0, 0, 0, 0, r, 0));
    }
    run_regs(&b.regs, &c);
}

#[test]
fn a_reset_clears_all_64_register_bits() {
    let b = blocks();
    let mut i = bits(1, 1);
    i.extend(bits(0, 22)); // the other 22 input bits, all 0
    assert_eq!(i.len(), 23);
    let (out, next) = step_eval(&b.regs, &i, &[true; 64]);
    assert_eq!((out, next), (0, 0));
}

#[test]
fn the_wrong_native_forms_agree_with_the_wrong_symbolic_forms() {
    // Enumeration cross-checks the native form with the concrete symbolic form on every
    // pattern (VER18 7.5; it is `Err` if they disagree), whatever the netlist does. So a wrong
    // specification with a wrong native form of the same kind passes it, and the netlist (which
    // is right) then fails the enumeration: the native form of each knob does what the symbolic
    // form of that knob does.
    let b = blocks();
    for (pop_beats_push, top_is_slot_ptr) in [(true, false), (false, true), (true, true)] {
        let wrong = wrong_stack(3, pop_beats_push, top_is_slot_ptr);
        let claim = Claim::step("gate/ingot4/stack-w3-both-wrong", "wrong", &wrong)
            .with_native(stack_native(wrong));
        let cut = import(&b.stack3).unwrap();
        let r = enumerate(&claim, &cut, 24, None, None)
            .unwrap_or_else(|e| panic!("{pop_beats_push} {top_is_slot_ptr}: {e}"));
        assert!(r.failing > 0, "{pop_beats_push} {top_is_slot_ptr}");
    }
    let wrong = RegsSpec {
        regs: 4,
        width: 1,
        port0_wins: true,
    };
    let claim =
        Claim::step("gate/ingot4/regs-both-wrong", "wrong", &wrong).with_native(regs_native(wrong));
    let cut = import(&b.regs4x1).unwrap();
    let r = enumerate(&claim, &cut, 24, None, None).expect("the native form agrees");
    assert_eq!(r.failing, 4 * 2 * 4 * 16);
}
