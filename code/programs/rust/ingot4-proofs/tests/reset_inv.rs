//! The slice-2 claims: reset (VER18 5.3), the stack-pointer invariant (5.5, 12.3), and the pure
//! mod-3 stack stated under it (5.2 with `Inv`, 8.8), with their negative controls.

use hnl_bricks_comb::{decoder_n, decrementer, equals_const, incrementer, mux_tree};
use hnl_bricks_mem::StackCfg;
use hnl_builder::NetlistBuilder;
use hnl_flat::{from_netlist, FlatNetlist, FlopKind};
use hw_proof::mutate::{apply, Mutation};
use hw_proof::{closure, rung_of, rungs, Claim, Code, Failure, Job, RowKind, Rung};
use ingot4_proofs::reset_spec::{zero_init, RstAt, ACC_RST, PC_RST, REGS_RST, STACK_RST};
use ingot4_proofs::stack_inv::{PtrNotThree, StackModSpec};
use ingot4_proofs::stack_spec::{Field, StackLayout};
use ingot4_proofs::{
    block_reset_claim, generate, jobs, limits, reset_id, stack_inv_claim, stack_under_inv_claim,
    Blocks, Specs, ACC_ID, INV_STACK12_ID, INV_STACK3_ID, INV_STACK8_ID, PC12_ID, PC8_ID,
    REGS4X1_ID, REGS_ID, STACK12_ID, STACK12_INV_ID, STACK3_ID, STACK3_INV_ID, STACK8_ID,
    STACK8_INV_ID,
};

fn blocks() -> Blocks {
    Blocks::build().expect("the blocks build")
}

fn counterexample(e: Failure) -> hw_proof::Counterexample {
    match e {
        Failure::Counterexample(c) => *c,
        other => panic!("expected a counterexample, got {other}"),
    }
}

/// The index, among the input *bits a model lists*, of the reset pin: every port before it counts
/// its width, except the clock, which is not a variable (a counterexample has no bit for it).
fn rst_bit(net: &FlatNetlist, rst: RstAt) -> usize {
    net.inputs[..rst.0]
        .iter()
        .filter(|p| p.name != "clk")
        .map(|p| p.width as usize)
        .sum()
}

/// The value of the stack pointer in a state vector (flop order of the width-`w` stack).
fn ptr_of(w: usize, s: &[bool]) -> u8 {
    let lay = StackLayout::new(w);
    let bit = |b: usize| {
        let k = lay.owner.iter().position(|&f| f == Field::Ptr(b)).unwrap();
        u8::from(s[k])
    };
    bit(0) | (bit(1) << 1)
}

// ------------------------------------------------------------------ reset --

/// `(claim id, the block, which rst predicate)` of the eight reset claims.
fn reset_cases(b: &Blocks) -> Vec<(&'static str, &FlatNetlist, RstAt)> {
    vec![
        (PC8_ID, &b.pc8, PC_RST),
        (PC12_ID, &b.pc12, PC_RST),
        (ACC_ID, &b.acc, ACC_RST),
        (STACK8_ID, &b.stack8, STACK_RST),
        (STACK12_ID, &b.stack12, STACK_RST),
        (STACK3_ID, &b.stack3, STACK_RST),
        (REGS_ID, &b.regs, REGS_RST),
        (REGS4X1_ID, &b.regs4x1, REGS_RST),
    ]
}

#[test]
fn the_rst_predicates_read_the_pin_named_rst() {
    let b = blocks();
    for (id, net, rst) in reset_cases(&b) {
        assert_eq!(net.inputs[rst.0].name, "rst", "{id}");
        assert_eq!(net.inputs[rst.0].width, 1, "{id}");
    }
}

#[test]
fn every_sequential_block_resets_to_all_zero_from_any_state() {
    let b = blocks();
    for (id, net, rst) in reset_cases(&b) {
        let claim = block_reset_claim(id, &rst, net.flops.len());
        let r = hw_proof::prove(&claim, net, &limits()).unwrap_or_else(|e| panic!("{id}: {e}"));
        assert_eq!(r.rows.len(), 1, "{id}");
        let row = &r.rows[0];
        assert_eq!(row.id, reset_id(id));
        assert_eq!(row.kind, Some(RowKind::Reset));
        assert_eq!(rung_of(row), Rung::Checked, "{id}");
        assert_eq!(row.conj_controls, Some((net.flops.len(), net.flops.len())));
    }
}

#[test]
fn a_reset_claim_with_a_wrong_initial_value_fails_on_that_bit() {
    let b = blocks();
    for (id, net, rst) in reset_cases(&b) {
        let n = net.flops.len();
        // Every kind of wrong: the first flop, the last flop.
        for bad in [0, n - 1] {
            let mut init = zero_init(n);
            init[bad] = true;
            let claim = Claim::reset(&reset_id(id), "wrong init", &rst, &init);
            let c = counterexample(hw_proof::prove(&claim, net, &limits()).unwrap_err());
            assert_eq!(c.claim, reset_id(id), "{id}");
            assert_eq!(
                c.groups,
                vec![format!("state bit {bad} after one reset clock")],
                "{id}"
            );
            assert!(
                c.i[rst_bit(net, rst)],
                "{id}: rst = 1 in the counterexample"
            );
        }
    }
}

#[test]
fn a_flop_that_is_set_instead_of_reset_is_not_reset_from_every_state() {
    // `FlopSibling` turns a DFF_R into a DFF_S, which forces the flop to 1 at reset: the claim
    // "after one reset clock every flop is 0" fails on that bit. (It does NOT remove the reset;
    // the next test does that.)
    let b = blocks();
    for (id, net, rst) in reset_cases(&b) {
        let mutant = apply(net, &Mutation::FlopSibling { flop: 0 }).expect("flop 0 has a reset");
        let claim = block_reset_claim(id, &rst, net.flops.len());
        let c = counterexample(hw_proof::prove(&claim, &mutant, &limits()).unwrap_err());
        assert_eq!(
            c.groups,
            vec!["state bit 0 after one reset clock".to_string()]
        );
        assert!(
            c.i[rst_bit(net, rst)],
            "{id}: rst = 1 in the counterexample"
        );
    }
}

#[test]
fn a_flop_whose_reset_is_really_removed_is_not_reset_from_every_state() {
    // Build the mutant by hand: the flop becomes a plain DFF with no reset pin. From the power-up
    // state (all zero) the design still looks reset, but not from a state where that flop is 1:
    // it then holds its value (or follows its data input) while `rst` is high.
    let b = blocks();
    for (id, net, rst) in reset_cases(&b) {
        let n = net.flops.len();
        for k in [0, n / 2, n - 1] {
            let mut m = net.clone();
            assert!(
                m.flops[k].r.is_some(),
                "{id}: flop {k} has a reset to remove"
            );
            m.flops[k].kind = FlopKind::Dff;
            m.flops[k].r = None;
            let claim = block_reset_claim(id, &rst, n);
            let c = counterexample(hw_proof::prove(&claim, &m, &limits()).unwrap_err());
            assert_eq!(
                c.groups,
                vec![format!("state bit {k} after one reset clock")],
                "{id} flop {k}"
            );
            assert!(
                c.i[rst_bit(net, rst)],
                "{id} flop {k}: rst = 1 in the counterexample"
            );
        }
    }
}

#[test]
fn the_zero_init_is_all_false_and_as_long_as_asked() {
    assert_eq!(zero_init(0), Vec::<bool>::new());
    assert_eq!(zero_init(3), [false, false, false]);
}

// ------------------------------------------------------------- invariant --

const INVS: [(&str, usize); 3] = [(INV_STACK8_ID, 8), (INV_STACK12_ID, 12), (INV_STACK3_ID, 3)];

fn stack_net_of(b: &Blocks, w: usize) -> &FlatNetlist {
    match w {
        8 => &b.stack8,
        12 => &b.stack12,
        _ => &b.stack3,
    }
}

#[test]
fn the_stack_pointer_is_never_three_by_one_induction() {
    let b = blocks();
    for (id, w) in INVS {
        let pred = PtrNotThree { w };
        let claim = stack_inv_claim(id, &STACK_RST, &pred);
        let r = hw_proof::prove(&claim, stack_net_of(&b, w), &limits())
            .unwrap_or_else(|e| panic!("{id}: {e}"));
        let ids: Vec<&str> = r.rows.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, [format!("{id}/base"), format!("{id}/step")]);
        for row in &r.rows {
            assert_eq!(row.k, Some(1));
            assert_eq!(rung_of(row), Rung::Checked);
        }
    }
}

/// The stack generator with the wrap removed from `ptr + 1`: a `+1` that goes from 2 to 3.
/// Everything else (names, ports, entries, read mux, pop path) is `hnl_builder`'s `stack`.
fn stack_without_the_wrap(w: usize) -> FlatNetlist {
    let cfg = StackCfg { depth: 3, width: w };
    let mut b = NetlistBuilder::new("ingot4_unused_root");
    let name = format!("stack_d3_w{w}");
    b.define_module(&name, |m| {
        let push = m.input_bit("push");
        let pop = m.input_bit("pop");
        let din = m.input("din", cfg.width);
        let clk = m.input_bit("clk");
        let rst = m.input_bit("rst");
        let ptr = m.wires("sp", 2);
        let one_c = m.konst(true);
        let zero_c = m.konst(false);
        // BUG: ptr + 1 with no `at_last` correction.
        let (inc, _) = incrementer(m, &ptr, one_c);
        let (minus, _) = decrementer(m, &ptr, one_c);
        let at_zero = equals_const(m, &ptr, 0);
        let wrap_val = vec![zero_c, one_c]; // 2 = 0b10, bit 0 first
        let dec = m.mux_bus(&minus, &wrap_val, at_zero);
        let after_pop = m.mux_bus(&ptr, &dec, pop);
        let next = m.mux_bus(&after_pop, &inc, push);
        m.dff_r_bus_into(&next, clk, rst, &ptr);
        let en = decoder_n(m, &inc, Some(push), 3);
        let ph = m.placeholder();
        let entries: Vec<_> = (0..3)
            .map(|i| {
                let q = m.wires(&format!("e{i}_q"), cfg.width);
                let we = en.get(i).copied().unwrap_or(ph);
                m.reg_we_into(&din, we, clk, rst, &q);
                q
            })
            .collect();
        let top = mux_tree(m, &entries, &ptr);
        m.output_bus("top", &top);
        m.output_bus("ptr", &ptr);
    });
    let mut nl = b.finish().expect("the mutant stack is a valid netlist");
    nl.top = name;
    from_netlist(&nl).expect("flattens")
}

#[test]
fn a_stack_whose_pointer_can_reach_three_breaks_the_invariant_step() {
    for w in [3, 8] {
        let net = stack_without_the_wrap(w);
        let lay_names = StackLayout::new(w).names();
        assert_eq!(
            net.flops.len(),
            lay_names.len(),
            "same flops as the real stack"
        );
        let pred = PtrNotThree { w };
        let claim = stack_inv_claim("gate/ingot4/inv/stack-ptr-nowrap", &STACK_RST, &pred);
        let c = counterexample(hw_proof::prove(&claim, &net, &limits()).unwrap_err());
        assert_eq!(c.claim, "gate/ingot4/inv/stack-ptr-nowrap/step");
        assert!(c.groups[0].contains("not preserved"), "{:?}", c.groups);
        // The pointer was 2, a push, no reset: 2 + 1 = 3.
        assert_eq!(ptr_of(w, &c.s), 2, "pre-state pointer");
        assert!(c.i[0], "push = 1");
        assert!(!c.i[rst_bit(&net, STACK_RST)], "rst = 0");
        // The base case still holds (reset gives 0): only the step fails.
        let reset = block_reset_claim("gate/ingot4/nowrap", &STACK_RST, net.flops.len());
        hw_proof::prove(&reset, &net, &limits()).expect("the mutant still resets to zero");
    }
}

// --------------------------------------------- the pure stack, under and not --

#[test]
fn the_pure_mod3_stack_holds_under_the_invariant() {
    let b = blocks();
    let s = Specs::default();
    let g = generate(&b, &s).expect("every claim passes");
    for id in [STACK8_INV_ID, STACK12_INV_ID, STACK3_INV_ID] {
        let rows: Vec<_> = g.rows.iter().filter(|r| r.id.starts_with(id)).collect();
        assert!(!rows.is_empty(), "{id}");
        let inv = rows[0].inv.clone().expect("cites an invariant");
        for r in &rows {
            assert_eq!(r.inv.as_deref(), Some(inv.as_str()));
            assert!(r.reset.as_deref().unwrap().ends_with("/reset"));
            // The citation closure: invariant base and step, then the reset row.
            assert_eq!(r.cites.len(), 3, "{id}: {:?}", r.cites);
        }
    }
    // Ranked through the closure, the SAT miter rows of the unconditioned width are checked;
    // a restricted enumeration is only `tested`.
    let rr = rungs(&g.rows);
    for (row, rung) in g.rows.iter().zip(&rr) {
        if row.id.ends_with("-under-inv/miter") {
            assert_eq!(*rung, Rung::Checked, "{}", row.id);
        }
        if row.id.ends_with("-under-inv/exhaustive") {
            assert_eq!(*rung, Rung::Tested, "{}", row.id);
            assert!(row.domain.starts_with("restricted:"), "{}", row.domain);
        }
    }
}

#[test]
fn without_the_invariant_the_pure_stack_is_sat_with_a_pointer_of_three() {
    // VER18 7.2's necessity control, done as a test (the engine has no M-relax yet): the same
    // specification, the same netlist, no `with_inv`. The specification's `(3 + 1) mod 3` and
    // its read of slot `(3 - 1) mod 3` differ from what the netlist does at 3.
    let b = blocks();
    for w in [3, 8, 12] {
        let spec = StackModSpec::new(w);
        let claim = Claim::step("gate/ingot4/stack-pure-no-inv", "no inv", &spec);
        let net = stack_net_of(&b, w);
        let c = counterexample(hw_proof::prove(&claim, net, &limits()).unwrap_err());
        assert_eq!(
            ptr_of(w, &c.s),
            3,
            "w = {w}: the only way to disagree is a pointer of 3"
        );
        assert!(
            !c.i[rst_bit(net, STACK_RST)],
            "w = {w}: not in reset (reset clears the pointer)"
        );
        // And the same specification under the invariant passes (the claim in the receipt).
        let pred = PtrNotThree { w };
        let under = stack_under_inv_claim(
            "gate/ingot4/stack-pure-under",
            "gate/ingot4/inv/x",
            "gate/ingot4/stack",
            &spec,
            &pred,
            &STACK_RST,
        );
        // `prove` alone does not honour the citation (only `gen` does, VER18 8.8): it runs the
        // miter with the invariant as its premise.
        hw_proof::prove(&under, net, &limits()).unwrap_or_else(|e| panic!("w = {w}: {e}"));
    }
}

#[test]
fn a_wrong_pure_stack_is_still_caught_under_the_invariant() {
    // Under Inv the claim has teeth: a stack that holds on pop (instead of moving the pointer)
    // differs on a pointer-1 state with pop = 1.
    struct Holds(StackModSpec);
    impl hw_proof::Spec for Holds {
        fn eval<D: hw_proof::BvDomain>(
            &self,
            d: &mut D,
            io: &hw_proof::SpecIo<D::V>,
        ) -> hw_proof::SpecOut<D::V> {
            let mut io2 = io.clone();
            let zero = d.constant(1, 0);
            io2.inputs[1] = zero; // the spec never sees a pop
            self.0.eval(d, &io2)
        }
    }
    let b = blocks();
    let spec = Holds(StackModSpec::new(3));
    let pred = PtrNotThree { w: 3 };
    // As the claim in the receipt does (`stack_under_inv_claim`): `rst` is named.
    let claim = Claim::step("gate/ingot4/stack-nopop", "wrong", &spec)
        .with_inv("gate/ingot4/inv/x", "gate/ingot4/reset/x", &pred)
        .with_rst(&STACK_RST);
    let c = counterexample(hw_proof::prove(&claim, &b.stack3, &limits()).unwrap_err());
    assert!(c.i[1], "pop = 1");
    assert!(
        !c.i[rst_bit(&b.stack3, STACK_RST)],
        "rst = 0: reset clears the state, so the specs agree in it"
    );
    assert_ne!(
        ptr_of(3, &c.s),
        3,
        "the counterexample is inside the invariant"
    );
}

#[test]
fn the_pure_spec_rejects_a_width_it_cannot_hold() {
    assert!(std::panic::catch_unwind(|| StackModSpec::new(0)).is_err());
    assert!(std::panic::catch_unwind(|| StackModSpec::new(17)).is_err());
    let ok = StackModSpec::new(16);
    assert_eq!(ok.w, 16);
    // A hand-built value past the range is refused when evaluated, not when built.
    let bad = StackModSpec { w: 17 };
    let b = blocks();
    let claim = Claim::step("gate/ingot4/stack-bad-w", "bad", &bad);
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = hw_proof::prove(&claim, &b.stack3, &limits());
    }))
    .is_err());
}

// ------------------------------------------------------------- citations --

#[test]
fn dropping_the_invariant_or_the_reset_from_the_job_list_refuses_the_citing_claim() {
    let b = blocks();
    let s = Specs::default();
    let all = jobs(&b, &s);
    let only = |skip: &str| -> Vec<Job<'_>> {
        jobs(&b, &s)
            .into_iter()
            .filter(|j| j.claim.id() != skip)
            .collect()
    };
    assert!(!all.is_empty());
    let want_inv = INV_STACK3_ID;
    let e = hw_proof::gen("ingot4", &limits(), &only(want_inv)).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    let want_reset = reset_id(STACK3_ID);
    let e = hw_proof::gen("ingot4", &limits(), &only(&want_reset)).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    // The closure view: the stack-3 step claim under Inv is refused, the rest is emitted.
    let jobs_no_inv = only(want_inv);
    let c = closure("ingot4", &limits(), &jobs_no_inv).unwrap();
    assert!(c.refused.iter().any(|r| r.claim == STACK3_INV_ID));
}
