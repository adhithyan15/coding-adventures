//! The input-port classification of the memory-port rule (VER18 5.6), and the consumer-side
//! check of `Row::supports_isa_equivalence`.
//!
//! The rule "the cone of a memory port holds no data input of its own clock" is checked
//! against the inputs the claim *declares*. Before this slice nothing forced every input to be
//! declared, so a claimant could name a spare pin the data input, leave the real ROM byte
//! unnamed, pin it to 0 with an `Env`, and obtain a row labelled `refine-obs` for which
//! `supports_isa_equivalence(&["addr"])` held although `addr` depends on the ROM byte
//! combinationally. Two fixes, tested here:
//!
//! * the engine: a claim that observes a memory port classifies **every** input port
//!   (`data_input` or `control_input`), exactly once;
//! * the consumer: `supports_isa_equivalence(memory, data)` also requires the named data
//!   inputs in the row's `data=` list, and refuses any row stated under an `Env`.

mod common;
use common::toy::*;
use hnl_flat::FlatNetlist;
use hw_proof::{
    closure, gen, prove, BvDomain, Claim, Code, Failure, Job, Limits, Pred, Refinement, Row,
    RowKind, SpecIo,
};

const INV: &str = "gate/toy/inv";
const RESET2: &str = "gate/toy/reset2";
const REFINE: &str = "gate/toy/refine";

/// `Env`: `rom[2:0] = 0`. It masks the combinational path `rom -> addr` of
/// [`ToyNet::AddrXorRom`] (the proof of concept of the review), and narrows the data input
/// of the correct netlist too.
struct RomLow0;
impl Pred for RomLow0 {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let low = d.slice(&io.inputs[PORT_ROM], 2, 0);
        let z = d.constant(3, 0);
        d.eq(&low, &z)
    }
}

/// The toy refinement with every declaration spelled out by the test: the memory-observing
/// base, to which a test adds the input declarations (and optionally an `Env`).
fn base<'a>(p: &'a ToyParts, env: Option<&'a RomLow0>) -> Refinement<'a> {
    let r = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(&p.rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph");
    match env {
        Some(e) => r.env("romlow0", e),
        None => r,
    }
}

fn jobs<'a>(
    net: &'a FlatNetlist,
    p: &'a ToyParts,
    r: &'a Refinement<'a>,
    env: Option<&'a RomLow0>,
) -> Vec<Job<'a>> {
    let mut inv = Claim::invariant(INV, "toy inv", &p.rst)
        .with_conjunct("z_low", &p.zlow)
        .with_conjunct("lat_clear", &p.lat_clear);
    if let Some(e) = env {
        inv = inv.with_env("romlow0", e);
    }
    vec![
        Job {
            claim: inv.into(),
            net,
        },
        Job {
            claim: Claim::reset_second_form_of(RESET2, r),
            net,
        },
        Job {
            claim: Claim::refine(REFINE, r, INV, RESET2),
            net,
        },
    ]
}

fn prove_alone(net: &FlatNetlist, r: &Refinement<'_>) -> Result<hw_proof::Report, Failure> {
    prove(
        &Claim::refine(REFINE, r, INV, RESET2),
        net,
        &Limits::default(),
    )
}

fn finding(r: Result<hw_proof::Report, Failure>, needle: &str) {
    match r {
        Err(Failure::Finding { code, message }) => {
            assert_eq!(code, Code::Hw10, "{message}");
            assert!(message.contains(needle), "{message:?} lacks {needle:?}");
        }
        other => panic!("expected HW10 mentioning {needle:?}, got {other:?}"),
    }
}

/// The refine row of a closure (there must be exactly one).
fn refine_row(rows: &[Row]) -> &Row {
    let mut it = rows.iter().filter(|r| r.kind == Some(RowKind::Refine));
    let row = it.next().expect("a refine row was emitted");
    assert!(it.next().is_none());
    row
}

// ------------------------------------------------------------ the proof of concept --

/// The review's PoC: `addr = (pc + phase) xor rom[2:0]`, a spare pin declared the data input,
/// an `Env` that pins the ROM byte. The netlist `AddrXorRomSpare` is the PoC's netlist.
#[test]
fn the_proof_of_concept_with_the_rom_left_unclassified_is_refused_at_gen_time() {
    let net = toy_cpu(ToyNet::AddrXorRomSpare);
    let (p, env) = (ToyParts::good(), RomLow0);
    // The PoC as it was: `spare` is the data input, `rom` is not mentioned at all.
    let r = base(&p, Some(&env))
        .data_input("spare")
        .control_input("rst");
    finding(prove_alone(&net, &r), "input port rom is not classified");
    let j = jobs(&net, &p, &r, Some(&env));
    // `gen` fails closed: no receipt for a refine claim whose inputs are not classified.
    match gen("toy", &Limits::default(), &j) {
        Err(Failure::Finding { code, message }) => {
            assert_eq!(code, Code::Hw10);
            assert!(
                message.contains("input port rom is not classified"),
                "{message}"
            );
        }
        other => panic!("expected HW10 from gen, got {:?}", other.map(|g| g.text)),
    }
    // `closure` emits the invariant and the reset rows and refuses the refine claim.
    let c = closure("toy", &Limits::default(), &j).unwrap();
    assert!(c.emitted.iter().all(|r| r.kind != Some(RowKind::Refine)));
    assert!(c.refused.iter().any(|f| f.claim == REFINE));
}

/// The PoC after the engine fix, with the ROM byte classified as control: the claim is now
/// *classified* but wrongly so, and the structural rule cannot see it (the declared data input
/// `spare` is in no cone). The row it yields is no basis for ISA equivalence: its `data=` list
/// lacks `rom`, and it is stated under an `Env`.
#[test]
fn the_misdeclared_row_is_rejected_by_the_consumer() {
    let net = toy_cpu(ToyNet::AddrXorRomSpare);
    let (p, env) = (ToyParts::good(), RomLow0);
    let r = base(&p, Some(&env))
        .data_input("spare")
        .control_input("rom")
        .control_input("rst");
    let c = closure("toy", &Limits::default(), &jobs(&net, &p, &r, Some(&env))).unwrap();
    let row = refine_row(&c.emitted);
    let iface = row.iface.as_deref().unwrap();
    assert!(iface.contains("data=spare"), "{iface}");
    assert!(iface.contains("env="), "{iface}");
    // The old one-argument predicate would have said yes here.
    assert!(!row.supports_isa_equivalence(&["addr"], &["rom"]));
    // ... and no argument that names the real data input can make it say yes.
    assert!(!row.supports_isa_equivalence(&["addr"], &["spare"]));
    assert!(!row.supports_isa_equivalence(&["addr"], &[]));
}

// ---------------------------------------------------------- the consumer-side check --

#[test]
fn a_row_supports_isa_equivalence_only_for_the_data_inputs_it_declared() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let r = p.refinement(); // data = rom, control = rst
    let c = closure("toy", &Limits::default(), &jobs(&net, &p, &r, None)).unwrap();
    let row = refine_row(&c.emitted);
    assert!(row.supports_isa_equivalence(&["addr"], &["rom"]));
    // `required_data` empty asks only that the row declares some data input.
    assert!(row.supports_isa_equivalence(&["addr"], &[]));
    // A name the row does not list as data (a control input, a name nobody declared).
    assert!(!row.supports_isa_equivalence(&["addr"], &["rst"]));
    assert!(!row.supports_isa_equivalence(&["addr"], &["rom", "spare"]));
    // The memory side is unchanged.
    assert!(!row.supports_isa_equivalence(&["acc"], &["rom"]));
    assert!(row.supports_isa_equivalence(&[], &["rom"]));
    // The control set is derivable, so the row grammar has no `control=` part.
    assert!(!row.iface.as_deref().unwrap().contains("control="));
}

#[test]
fn a_row_stated_under_an_env_is_never_a_basis_for_isa_equivalence() {
    let net = toy_cpu(ToyNet::Good);
    let (p, env) = (ToyParts::good(), RomLow0);
    // Honest declarations and a correct netlist: only the Env disqualifies the row.
    let r = base(&p, Some(&env)).data_input("rom").control_input("rst");
    let c = closure("toy", &Limits::default(), &jobs(&net, &p, &r, Some(&env))).unwrap();
    let row = refine_row(&c.emitted);
    assert!(row.env.is_some(), "the row records the env id");
    assert!(!row.supports_isa_equivalence(&["addr"], &["rom"]));
    // The same row with its `env` field cleared (a hand-built copy) is still refused through
    // the `env=` part of the iface, and the grammar check refuses a row that disagrees.
    let mut hand = row.clone();
    hand.env = None;
    assert!(!hand.supports_isa_equivalence(&["addr"], &["rom"]));
    // The row of the same claim without an Env is a basis.
    let r = base(&p, None).data_input("rom").control_input("rst");
    let c = closure("toy", &Limits::default(), &jobs(&net, &p, &r, None)).unwrap();
    assert!(refine_row(&c.emitted).supports_isa_equivalence(&["addr"], &["rom"]));
}

// ------------------------------------------------------------------- the engine side --

#[test]
fn control_input_is_the_other_half_of_the_classification() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    // The happy path: rom is data, rst is control, the clock pin needs no declaration.
    let r = base(&p, None).data_input("rom").control_input("rst");
    assert!(prove_alone(&net, &r).is_ok());
    // An unclassified input is refused, naming the port; and the order of declarations is
    // irrelevant.
    finding(
        prove_alone(&net, &base(&p, None).data_input("rom")),
        "input port rst is not classified",
    );
    let r = base(&p, None).control_input("rst").data_input("rom");
    assert!(prove_alone(&net, &r).is_ok());
    // Declaring the clock pin is harmless (it is exempt from the requirement, not forbidden).
    let r = base(&p, None)
        .data_input("rom")
        .control_input("rst")
        .control_input("clk");
    assert!(prove_alone(&net, &r).is_ok());
}

#[test]
fn a_port_declared_both_ways_twice_or_not_at_all_is_hw10() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    // both
    finding(
        prove_alone(
            &net,
            &base(&p, None)
                .data_input("rom")
                .control_input("rst")
                .control_input("rom"),
        ),
        "both a data input and a control input",
    );
    // twice (control)
    finding(
        prove_alone(
            &net,
            &base(&p, None)
                .data_input("rom")
                .control_input("rst")
                .control_input("rst"),
        ),
        "control input rst is declared twice",
    );
    // twice (data), by name
    finding(
        prove_alone(
            &net,
            &base(&p, None)
                .data_input("rom")
                .data_input("rom")
                .control_input("rst"),
        ),
        "data input rom is declared twice",
    );
    // twice (the clock pin has no primary-input bit: the name is what collides)
    finding(
        prove_alone(
            &net,
            &base(&p, None)
                .data_input("rom")
                .data_input("clk")
                .data_input("clk"),
        ),
        "data input clk is declared twice",
    );
    // unknown
    finding(
        prove_alone(
            &net,
            &base(&p, None)
                .data_input("rom")
                .control_input("rst")
                .control_input("nope"),
        ),
        "control input nope is declared but the netlist has no such input",
    );
    // more declarations than ports: bounded before any scan
    finding(
        prove_alone(
            &net,
            &base(&p, None)
                .data_input("rom")
                .control_input("rst")
                .control_input("clk")
                .control_input("rst"),
        ),
        "more control input declarations",
    );
    // a hostile name is never echoed raw (it is not a port, and the message goes via echo)
    let hostile = "evil\n\u{1b}[31mname";
    match prove_alone(
        &net,
        &base(&p, None)
            .data_input("rom")
            .control_input("rst")
            .control_input(hostile),
    ) {
        Err(Failure::Finding { code, message }) => {
            assert_eq!(code, Code::Hw10);
            assert!(
                !message.contains('\n') && !message.contains('\u{1b}'),
                "{message:?}"
            );
        }
        other => panic!("expected HW10, got {other:?}"),
    };
}

/// A claim that observes no memory port is not required to classify its inputs (its row says
/// "correct given supplied bytes" and is never an ISA-equivalence basis), but whatever it does
/// declare is checked, so a typo or a double declaration is still refused.
#[test]
fn a_claim_without_a_memory_port_may_declare_control_inputs_but_need_not() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    fn no_mem(p: &ToyParts) -> Refinement<'_> {
        Refinement::new(&p.isa, TOY_SRC, 2)
            .abs(toy_abs())
            .boundary("phase0", &p.phase0)
            .inv(&p.zlow)
            .inv(&p.lat_clear)
            .rst(&p.rst)
            .observe("addr")
            .observe("acc")
            .ignore_output("ph")
    }
    // Nothing declared: accepted, and the row is the no-observation one.
    let rep = prove_alone(&net, &no_mem(&p)).expect("no memory port: no classification required");
    assert_eq!(rep.rows[0].label, hw_proof::labels::LABEL_REFINE_NO_OBS);
    assert!(!rep.rows[0].supports_isa_equivalence(&[], &[]));
    // Control inputs declared: accepted, still the no-observation row.
    let rep = prove_alone(&net, &no_mem(&p).control_input("rst")).unwrap();
    assert_eq!(rep.rows[0].label, hw_proof::labels::LABEL_REFINE_NO_OBS);
    // What is declared is still checked.
    finding(
        prove_alone(&net, &no_mem(&p).control_input("nope")),
        "no such input",
    );
    finding(
        prove_alone(&net, &no_mem(&p).control_input("rst").control_input("rst")),
        "declared twice",
    );
    finding(
        prove_alone(&net, &no_mem(&p).data_input("rom").control_input("rom")),
        "both a data input and a control input",
    );
}
