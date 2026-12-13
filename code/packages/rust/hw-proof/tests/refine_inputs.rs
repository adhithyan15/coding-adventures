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
//!
//! ## The second round: `Rst` as an `Env` by another name
//!
//! The refinement assumes `NOT Rst(i_k)` at every clock, and `Rst` could read any input bit,
//! the declared data inputs included. So the restriction refused as an `Env` could be moved
//! into `Rst`, on a netlist that really does reset on those ROM bytes (the second form of
//! `reset` then holds). Two more fixes, tested in the last section:
//!
//! * the engine: for a claim that observes a memory port, the cone of `Rst` and of `Env` may
//!   hold no bit of a declared data input (`HW10`, in the refine claim and in its second-form
//!   reset claim);
//! * the consumer: `supports_isa_equivalence` answers `false` for an empty `required_memory`
//!   or `required_data`. The guard protects the inputs the row lists under `data=`; only the
//!   consumer knows which pin *is* the ROM byte, so it must say.
//!
//! ## The third round: a control pin inside `Rst`
//!
//! `Rst = rst | test` narrows a *control* input the same way (the claim never sees
//! `test = 1`). So inputs have a third class, `reset_input`; in a memory-observing claim `Rst`
//! may read reset inputs only (`HW10`); the refine row lists them (`reset=`); and
//! `supports_isa_equivalence(memory, data, reset)` requires the row's reset list to be
//! exactly the consumer's.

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
    let r = base(&p, Some(&env)).data_input("spare").reset_input("rst");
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
        .reset_input("rst");
    let c = closure("toy", &Limits::default(), &jobs(&net, &p, &r, Some(&env))).unwrap();
    let row = refine_row(&c.emitted);
    let iface = row.iface.as_deref().unwrap();
    assert!(iface.contains("data=spare"), "{iface}");
    assert!(iface.contains("env="), "{iface}");
    // The old one-argument predicate would have said yes here.
    assert!(!row.supports_isa_equivalence(&["addr"], &["rom"], &["rst"]));
    // ... and no argument can make it say yes: the row is stated under an Env.
    assert!(!row.supports_isa_equivalence(&["addr"], &["spare"], &["rst"]));
    assert!(!row.supports_isa_equivalence(&["addr"], &[], &["rst"]));
}

// ---------------------------------------------------------- the consumer-side check --

#[test]
fn a_row_supports_isa_equivalence_only_for_the_data_inputs_it_declared() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let r = p.refinement(); // data = rom, reset = rst
    let c = closure("toy", &Limits::default(), &jobs(&net, &p, &r, None)).unwrap();
    let row = refine_row(&c.emitted);
    assert!(row.supports_isa_equivalence(&["addr"], &["rom"], &["rst"]));
    // An empty list is not "no requirement": the consumer must name the cut memory's data
    // and address ports, or the row would be taken at its own word for which pins they are.
    assert!(!row.supports_isa_equivalence(&["addr"], &[], &["rst"]));
    assert!(!row.supports_isa_equivalence(&[], &["rom"], &["rst"]));
    assert!(!row.supports_isa_equivalence(&[], &[], &["rst"]));
    // A name the row does not list as data (a control input, a name nobody declared).
    assert!(!row.supports_isa_equivalence(&["addr"], &["rst"], &["rst"]));
    assert!(!row.supports_isa_equivalence(&["addr"], &["rom", "spare"], &["rst"]));
    // The memory side is unchanged.
    assert!(!row.supports_isa_equivalence(&["acc"], &["rom"], &["rst"]));
    // The control set is derivable, so the row grammar has no `control=` part.
    assert!(!row.iface.as_deref().unwrap().contains("control="));
}

/// Any `Env` disqualifies the row, even one that excludes nothing. (An `Env` that reads the
/// data input is refused earlier, at gen time: see the last section. This is the `Env` an
/// engine accepts: one that reads no data input.)
#[test]
fn a_row_stated_under_an_env_is_never_a_basis_for_isa_equivalence() {
    let net = toy_cpu(ToyNet::Good);
    let (p, env) = (ToyParts::good(), common::Const(true));
    // Honest declarations and a correct netlist: only the Env disqualifies the row.
    let r = p.refinement().env("always", &env);
    let j = vec![
        Job {
            claim: Claim::invariant(INV, "toy inv", &p.rst)
                .with_conjunct("z_low", &p.zlow)
                .with_conjunct("lat_clear", &p.lat_clear)
                .with_env("always", &env)
                .into(),
            net: &net,
        },
        Job {
            claim: Claim::reset_second_form_of(RESET2, &r),
            net: &net,
        },
        Job {
            claim: Claim::refine(REFINE, &r, INV, RESET2),
            net: &net,
        },
    ];
    let c = closure("toy", &Limits::default(), &j).unwrap();
    let row = refine_row(&c.emitted);
    assert!(row.env.is_some(), "the row records the env id");
    assert!(!row.supports_isa_equivalence(&["addr"], &["rom"], &["rst"]));
    // The same row with its `env` field cleared (a hand-built copy) is still refused through
    // the `env=` part of the iface, and the grammar check refuses a row that disagrees.
    let mut hand = row.clone();
    hand.env = None;
    assert!(!hand.supports_isa_equivalence(&["addr"], &["rom"], &["rst"]));
    // The row of the same claim without an Env is a basis.
    let r = base(&p, None).data_input("rom").reset_input("rst");
    let c = closure("toy", &Limits::default(), &jobs(&net, &p, &r, None)).unwrap();
    assert!(refine_row(&c.emitted).supports_isa_equivalence(&["addr"], &["rom"], &["rst"]));
}

// ------------------------------------------------------------------- the engine side --

#[test]
fn control_input_is_the_other_half_of_the_classification() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    // The happy path: rom is data, rst is the reset pin, the clock pin needs no declaration.
    let r = base(&p, None).data_input("rom").reset_input("rst");
    assert!(prove_alone(&net, &r).is_ok());
    // An unclassified input is refused, naming the port; and the order of declarations is
    // irrelevant.
    finding(
        prove_alone(&net, &base(&p, None).data_input("rom")),
        "input port rst is not classified",
    );
    let r = base(&p, None).reset_input("rst").data_input("rom");
    assert!(prove_alone(&net, &r).is_ok());
    // Declaring the clock pin is harmless (it is exempt from the requirement, not forbidden).
    let r = base(&p, None)
        .data_input("rom")
        .reset_input("rst")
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
                .reset_input("rst")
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
                .reset_input("rst"),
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
                .reset_input("rst")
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
                .reset_input("rst")
                .control_input("clk")
                .reset_input("rst"),
        ),
        "more control input declarations",
    );
    // a hostile name is never echoed raw (it is not a port, and the message goes via echo)
    let hostile = "evil\n\u{1b}[31mname";
    match prove_alone(
        &net,
        &base(&p, None)
            .data_input("rom")
            .reset_input("rst")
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
    assert!(!rep.rows[0].supports_isa_equivalence(&[], &[], &["rst"]));
    // Control inputs declared: accepted, still the no-observation row.
    let rep = prove_alone(&net, &no_mem(&p).reset_input("rst")).unwrap();
    assert_eq!(rep.rows[0].label, hw_proof::labels::LABEL_REFINE_NO_OBS);
    // What is declared is still checked.
    finding(
        prove_alone(&net, &no_mem(&p).control_input("nope")),
        "no such input",
    );
    finding(
        prove_alone(&net, &no_mem(&p).reset_input("rst").reset_input("rst")),
        "declared twice",
    );
    finding(
        prove_alone(&net, &no_mem(&p).data_input("rom").control_input("rom")),
        "both a data input and a control input",
    );
}

// ------------------------------------- the second round: no predicate narrows the data --

/// `Rst = rst | rom[3]`: a "reset" that also reads bit 3 of the ROM byte (every 2-byte
/// opcode). Its negation, which the refinement assumes at every clock, is `rom[3] = 0`.
struct RstOrTwoByte;
impl Pred for RstOrTwoByte {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let b3 = d.bit(&io.inputs[PORT_ROM], 3);
        d.or(&io.inputs[PORT_RST], &b3)
    }
}

/// `Rst = rst | rom[2:0] /= 0`: the `Env` of the first proof of concept (`rom[2:0] = 0`),
/// negated and moved into the reset predicate.
struct RstOrPayload;
impl Pred for RstOrPayload {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let low = d.slice(&io.inputs[PORT_ROM], 2, 0);
        let z = d.constant(3, 0);
        let is0 = d.eq(&low, &z);
        let n = d.not(&is0);
        d.or(&io.inputs[PORT_RST], &n)
    }
}

/// The three jobs of a toy closure whose invariant claim is stated under reset predicate `rst`.
fn jobs_under<'a, P: Pred>(
    net: &'a FlatNetlist,
    p: &'a ToyParts,
    r: &'a Refinement<'a>,
    rst: &'a P,
) -> Vec<Job<'a>> {
    vec![
        Job {
            claim: Claim::invariant(INV, "toy inv", rst)
                .with_conjunct("z_low", &p.zlow)
                .with_conjunct("lat_clear", &p.lat_clear)
                .into(),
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

fn prove_second(net: &FlatNetlist, r: &Refinement<'_>) -> Result<hw_proof::Report, Failure> {
    prove(
        &Claim::reset_second_form_of(RESET2, r),
        net,
        &Limits::default(),
    )
}

/// The toy refinement with reset predicate `rst` and bound `k`; `memory` says whether `addr`
/// is observed as a memory port (with `rom` the data input) or as an optional pin.
fn under_rst<'a, P: Pred>(p: &'a ToyParts, rst: &'a P, k: u32, memory: bool) -> Refinement<'a> {
    let r = Refinement::new(&p.isa, TOY_SRC, k)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(rst);
    // (`obs` answers in declaration order: `addr`, then `acc`.)
    let r = if memory {
        r.observe_memory("addr")
            .data_input("rom")
            .reset_input("rst")
    } else {
        r.observe("addr")
    };
    r.observe("acc").ignore_output("ph")
}

/// **Attack 1, refused at gen time (`HW10`).** The toy CPU whose every 2-byte instruction is
/// wrong, with a reset network that also fires on `rom[3]`. `Rst = rst | rom[3]`, `K = 1`,
/// honest port declarations (`data = rom`), no `Env`. Before the fix `gen` succeeded and
/// `supports_isa_equivalence(&["addr"], &["rom"], &["rst"])` was true, for a CPU that cannot execute
/// any 2-byte instruction.
#[test]
fn an_rst_that_reads_the_data_input_is_refused_at_gen_time() {
    let net = toy_cpu(ToyNet::PcNoSkipRomReset);
    let (p, rst) = (ToyParts::good(), RstOrTwoByte);
    let r = under_rst(&p, &rst, 1, true);
    // The refine claim and its second-form reset claim are each refused, naming the port.
    finding(prove_alone(&net, &r), "Rst reads bit");
    finding(prove_alone(&net, &r), "data input rom");
    finding(prove_second(&net, &r), "Rst reads bit");
    // `gen` fails closed: there is no receipt, so no row to ask the predicate about.
    let j = jobs_under(&net, &p, &r, &rst);
    match gen("toy", &Limits::default(), &j) {
        Err(Failure::Finding { code, message }) => {
            assert_eq!(code, Code::Hw10);
            assert!(message.contains("Rst reads bit"), "{message}");
        }
        other => panic!("expected HW10 from gen, got {:?}", other.map(|g| g.text)),
    }
    let c = closure("toy", &Limits::default(), &j).unwrap();
    assert!(c
        .emitted
        .iter()
        .all(|r| !matches!(r.kind, Some(RowKind::Refine | RowKind::ResetSecondForm))));
    assert!(c.refused.iter().any(|f| f.claim == REFINE));
    assert!(c.refused.iter().any(|f| f.claim == RESET2));

    // The attack is real, not an artefact of the test: the very same predicates on a claim
    // that observes NO memory port (where `Rst` may read the ROM byte) are proved, by `gen`.
    // That row is "correct given supplied bytes" and never a basis for ISA equivalence.
    let weak = under_rst(&p, &rst, 1, false);
    let j = jobs_under(&net, &p, &weak, &rst);
    let g = gen("toy", &Limits::default(), &j).expect("the narrowed claim is provable");
    let row = refine_row(&g.rows);
    assert_eq!(row.label, hw_proof::labels::LABEL_REFINE_NO_OBS);
    assert!(!row.supports_isa_equivalence(&["addr"], &["rom"], &["rst"]));

    // And with an honest `Rst` (the reset pin alone) the bug is found: no K helps.
    for k in [1, 2] {
        let honest = under_rst(&p, &p.rst, k, true);
        match prove_alone(&net, &honest) {
            Err(Failure::Counterexample(_)) => {}
            other => panic!("K = {k}: expected a counterexample, got {other:?}"),
        }
    }
}

/// **Attack 2.** The first proof of concept with its `Env` moved into
/// `Rst = rst | rom[2:0] /= 0`: `addr = (pc + phase) xor rom[2:0]`, the spare pin declared
/// the data input.
///
/// * The real ROM byte declared a *control* input (the PoC as written): **refused at gen time
///   (`HW10`)**, since `Rst` may read reset inputs only.
/// * The real ROM byte declared a *reset* input (the only declaration under which `Rst` may
///   read it): **refused at gen time (`HW10`)**, since a reset input of a memory-observing
///   claim is one bit and the ROM byte is wider. (Before that rule the row was emitted, said
///   `data=spare,reset=rom+rst`, and only the predicate refused it.)
#[test]
fn the_env_moved_into_rst_with_the_rom_misdeclared_is_refused_by_the_predicate() {
    let net = toy_cpu(ToyNet::AddrXorRomSpareRomReset);
    let (p, rst) = (ToyParts::good(), RstOrPayload);
    let start = || {
        Refinement::new(&p.isa, TOY_SRC, 2)
            .abs(toy_abs())
            .boundary("phase0", &p.phase0)
            .inv(&p.zlow)
            .inv(&p.lat_clear)
            .rst(&rst)
            .observe_memory("addr")
            .observe("acc")
            .ignore_output("ph")
            .reset_input("rst")
    };
    // The PoC as it was written: rom is "control".
    let r = start().data_input("spare").control_input("rom");
    finding(
        prove_alone(&net, &r),
        "control input rom, which is not declared a reset input",
    );
    finding(prove_second(&net, &r), "control input rom");
    let j = jobs_under(&net, &p, &r, &rst);
    assert_eq!(
        gen("toy", &Limits::default(), &j)
            .map(|g| g.text)
            .unwrap_err()
            .code(),
        Some(Code::Hw10)
    );

    // The strongest misdeclaration left was: rom is a "reset" pin (`gen` succeeded, the row
    // said `data=spare,reset=rom+rst` and only the predicate refused it). A reset input of a
    // memory-observing claim is now one bit, so the eight-bit ROM byte cannot be one, and the
    // claim is refused at gen time (security re-review, LOW: a wide reset port hid a pin).
    let r = start().data_input("spare").reset_input("rom");
    finding(prove_alone(&net, &r), "reset input rom is");
    let j = jobs_under(&net, &p, &r, &rst);
    assert_eq!(
        gen("toy", &Limits::default(), &j)
            .map(|g| g.text)
            .unwrap_err()
            .code(),
        Some(Code::Hw10)
    );

    // Declared honestly (`rom` is the data input), the same claim is refused at gen time:
    // `Rst` reads the data input and the address cone holds it.
    let honest = start().data_input("rom").control_input("spare");
    assert!(matches!(
        prove_alone(&net, &honest),
        Err(Failure::Finding {
            code: Code::Hw10,
            ..
        })
    ));
    finding(prove_second(&net, &honest), "data input rom");
    let j = jobs_under(&net, &p, &honest, &rst);
    assert_eq!(
        gen("toy", &Limits::default(), &j)
            .map(|g| g.text)
            .unwrap_err()
            .code(),
        Some(Code::Hw10)
    );
}

/// An `Env` that reads the data input is refused at gen time as well (it was only refused by
/// the predicate before): honest declarations, the correct netlist, `Env: rom[2:0] = 0`.
#[test]
fn an_env_that_reads_the_data_input_is_refused_at_gen_time() {
    let net = toy_cpu(ToyNet::Good);
    let (p, env) = (ToyParts::good(), RomLow0);
    let r = base(&p, Some(&env)).data_input("rom").reset_input("rst");
    finding(prove_alone(&net, &r), "Env reads bit");
    finding(prove_second(&net, &r), "Env reads bit");
    let j = jobs(&net, &p, &r, Some(&env));
    assert_eq!(
        gen("toy", &Limits::default(), &j)
            .map(|g| g.text)
            .unwrap_err()
            .code(),
        Some(Code::Hw10)
    );
    // The guard is on bits, whichever port they come in by: with the data input declared
    // first or last, and with `Rst` written as a narrower predicate (`rst & rom[0]`).
    let narrow = RstAndRom0;
    finding(
        prove_alone(&net, &under_rst(&p, &narrow, 2, true)),
        "Rst reads bit",
    );
    finding(
        prove_second(&net, &under_rst(&p, &narrow, 2, true)),
        "Rst reads bit",
    );
}

/// The honest claims still pass. `Rst` reads the reset pin alone; the claim has no `Env`.
#[test]
fn an_honest_rst_over_the_reset_pin_alone_still_passes() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    // The stock refinement (data = rom, control = rst, Rst = the rst pin).
    let r = p.refinement();
    assert!(prove_alone(&net, &r).is_ok());
    assert!(prove_second(&net, &r).is_ok());
    let g = gen("toy", &Limits::default(), &jobs(&net, &p, &r, None)).expect("honest claim");
    assert!(refine_row(&g.rows).supports_isa_equivalence(&["addr"], &["rom"], &["rst"]));
    // The same thing spelled through this file's helper, K = 2.
    let r = under_rst(&p, &p.rst, 2, true);
    let g = gen("toy", &Limits::default(), &jobs_under(&net, &p, &r, &p.rst)).unwrap();
    assert!(refine_row(&g.rows).supports_isa_equivalence(&["addr"], &["rom"], &["rst"]));
}

/// The guard is for claims that observe a memory port. A claim without one ("correct given
/// supplied bytes") may state an `Rst` or an `Env` over the ROM byte, in both forms; its row
/// carries the no-observation label and is never an ISA-equivalence basis.
#[test]
fn a_claim_without_a_memory_port_may_still_read_the_rom_in_rst_and_env() {
    let net = toy_cpu(ToyNet::Good);
    let (p, narrow, env) = (ToyParts::good(), RstAndRom0, RomLow0);
    // Declaring the data input does not turn the guard on: only a memory port does.
    let r = under_rst(&p, &narrow, 2, false).data_input("rom");
    assert!(prove_second(&net, &r).is_ok());
    let r = under_rst(&p, &p.rst, 2, false)
        .data_input("rom")
        .env("romlow0", &env);
    assert!(prove_second(&net, &r).is_ok());
    let rep = prove_alone(&net, &r).expect("a no-observation claim under an Env over the ROM");
    assert_eq!(rep.rows[0].label, hw_proof::labels::LABEL_REFINE_NO_OBS);
    assert!(!rep.rows[0].supports_isa_equivalence(&["addr"], &["rom"], &["rst"]));
}

// ------------------------------------------- the third round: a control pin inside Rst --

/// `Rst = rst | test`: a "reset" that also reads a control pin. Its negation, which the
/// refinement assumes at every clock, is `test = 0`.
struct RstOrTest;
impl Pred for RstOrTest {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        d.or(&io.inputs[PORT_RST], &io.inputs[PORT_EXTRA])
    }
}

/// The memory-observing toy refinement over [`ToyNet::TestPinReset`], reset predicate `rst`,
/// with `test` declared a reset input (`test_is_reset`) or a control input.
fn with_test_pin<'a, P: Pred>(p: &'a ToyParts, rst: &'a P, test_is_reset: bool) -> Refinement<'a> {
    let r = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(rst)
        .observe_memory("addr")
        .observe("acc")
        .ignore_output("ph")
        .data_input("rom")
        .reset_input("rst");
    if test_is_reset {
        r.reset_input("test")
    } else {
        r.control_input("test")
    }
}

/// **Attack 3.** A netlist that is wrong whenever its `test` pin is high (and resets on it),
/// proved with `Rst = rst | test`: the same narrowing as attack 1, through a control input.
///
/// * `test` declared a control input (what it is): **refused at gen time (`HW10`)**, in the
///   refine claim and in the second form, because `Rst` may read reset inputs only.
/// * `test` declared a reset input (the lie the engine cannot see through): `gen` succeeds,
///   the row says `reset=rst+test`, and it is **refused by the predicate** for a consumer
///   that names `rst` as the reset pin.
#[test]
fn an_rst_that_reads_a_control_pin_is_refused_at_gen_time_or_by_the_predicate() {
    let net = toy_cpu(ToyNet::TestPinReset);
    let (p, rst) = (ToyParts::good(), RstOrTest);

    // Declared as what it is.
    let r = with_test_pin(&p, &rst, false);
    finding(prove_alone(&net, &r), "Rst reads bit");
    finding(prove_alone(&net, &r), "control input test");
    finding(prove_second(&net, &r), "control input test");
    let j = jobs_under(&net, &p, &r, &rst);
    match gen("toy", &Limits::default(), &j) {
        Err(Failure::Finding { code, message }) => {
            assert_eq!(code, Code::Hw10);
            assert!(message.contains("not declared a reset input"), "{message}");
        }
        other => panic!("expected HW10 from gen, got {:?}", other.map(|g| g.text)),
    }

    // Declared a reset input: provable, and the row says so in clear.
    let r = with_test_pin(&p, &rst, true);
    let j = jobs_under(&net, &p, &r, &rst);
    let g = gen("toy", &Limits::default(), &j).expect("the claim with test as a reset is provable");
    let row = refine_row(&g.rows);
    let iface = row.iface.as_deref().unwrap();
    assert!(iface.contains(",data=rom,reset=rst+test,mem=1"), "{iface}");
    // The consumer names the reset pin: the extra pin in the row's list refuses it.
    assert!(!row.supports_isa_equivalence(&["addr"], &["rom"], &["rst"]));
    assert!(!row.supports_isa_equivalence(&["addr"], &["rom"], &["test"]));
    assert!(!row.supports_isa_equivalence(&["addr"], &["rom"], &[]));
    // Only a consumer that itself calls `test` a reset pin accepts it: it asked for a claim
    // that holds while neither is asserted, and that is what the row proves.
    assert!(row.supports_isa_equivalence(&["addr"], &["rom"], &["rst", "test"]));
    assert!(row.supports_isa_equivalence(&["addr"], &["rom"], &["test", "rst"]));

    // With an honest `Rst` (the reset pin alone) the netlist is found out, however `test`
    // is declared.
    for test_is_reset in [false, true] {
        let honest = with_test_pin(&p, &p.rst, test_is_reset);
        match prove_alone(&net, &honest) {
            Err(Failure::Counterexample(_)) => {}
            other => panic!("expected a counterexample, got {other:?}"),
        }
    }
}

/// The reset inputs follow the declaration rules of the other classes, and the honest claim's
/// row names its reset pin, which the consumer must match exactly.
#[test]
fn reset_input_is_the_third_class_and_the_row_lists_it() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    // The honest claim: data = rom, reset = rst, Rst reads rst.
    let r = p.refinement();
    let g = gen("toy", &Limits::default(), &jobs(&net, &p, &r, None)).unwrap();
    let row = refine_row(&g.rows);
    assert!(row
        .iface
        .as_deref()
        .unwrap()
        .ends_with(",data=rom,reset=rst,mem=1"));
    assert!(row.supports_isa_equivalence(&["addr"], &["rom"], &["rst"]));
    // Exactly: not a superset, not a subset, not nothing, not another name.
    assert!(!row.supports_isa_equivalence(&["addr"], &["rom"], &["rst", "test"]));
    assert!(!row.supports_isa_equivalence(&["addr"], &["rom"], &[]));
    assert!(!row.supports_isa_equivalence(&["addr"], &["rom"], &["rom"]));
    // The second-form row has no port lists and is never a basis.
    let second = g
        .rows
        .iter()
        .find(|r| r.kind == Some(RowKind::ResetSecondForm))
        .unwrap();
    assert!(!second.iface.as_deref().unwrap().contains("reset="));

    // `rst` declared a control input: classified, but `Rst` reads it, so HW10.
    finding(
        prove_alone(&net, &base(&p, None).data_input("rom").control_input("rst")),
        "control input rst, which is not declared a reset input",
    );
    finding(
        prove_second(&net, &base(&p, None).data_input("rom").control_input("rst")),
        "control input rst",
    );
    // The declaration rules.
    finding(
        prove_alone(
            &net,
            &base(&p, None)
                .data_input("rom")
                .reset_input("rst")
                .reset_input("rst"),
        ),
        "reset input rst is declared twice",
    );
    finding(
        prove_alone(
            &net,
            &base(&p, None)
                .data_input("rom")
                .reset_input("rst")
                .reset_input("nope"),
        ),
        "reset input nope is declared but the netlist has no such input",
    );
    finding(
        prove_alone(&net, &base(&p, None).data_input("rom").reset_input("rom")),
        "a reset input and also a data or control input",
    );
    finding(
        prove_alone(
            &net,
            &base(&p, None)
                .data_input("rom")
                .control_input("rst")
                .reset_input("rst"),
        ),
        "a reset input and also a data or control input",
    );
    // A claim with no memory port need not declare reset inputs, and its Rst is not guarded;
    // what it does declare is validated and listed.
    let no_mem = Refinement::new(&p.isa, TOY_SRC, 2)
        .abs(toy_abs())
        .boundary("phase0", &p.phase0)
        .inv(&p.zlow)
        .inv(&p.lat_clear)
        .rst(&p.rst)
        .observe("addr")
        .observe("acc")
        .ignore_output("ph");
    let rep = prove_alone(&net, &no_mem).unwrap();
    assert!(rep.rows[0]
        .iface
        .as_deref()
        .unwrap()
        .contains(",data=,reset=,mem=0"));
}

/// The input ports of the netlist are bounded by `max_refine_ports`, like its output ports,
/// before any declaration is matched against them (security re-review, INFO: the
/// classification costs ports times declarations). Both forms check it.
#[test]
fn the_input_ports_are_bounded_like_the_output_ports() {
    let net = toy_cpu(ToyNet::Good);
    let p = ToyParts::good();
    let r = base(&p, None).data_input("rom").reset_input("rst");
    let tight = Limits {
        max_refine_ports: 1,
        ..Limits::default()
    };
    for got in [
        hw_proof::prove(&Claim::refine(REFINE, &r, INV, RESET2), &net, &tight),
        hw_proof::prove(&Claim::reset_second_form_of(RESET2, &r), &net, &tight),
    ] {
        match got {
            Err(Failure::Finding { code, message, .. }) => {
                assert_eq!(code, Code::Hw01);
                assert!(
                    message.contains("input ports, over the limit 1"),
                    "{message}"
                );
            }
            other => panic!("expected HW01, got {other:?}"),
        }
    }
}
