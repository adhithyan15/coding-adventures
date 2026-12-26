//! Concrete and symbolic agree (spec section 12, items 3 and 7), and the structural support
//! check of section 3.1: `io` and the fetch addresses never read `rdata`, and an instruction
//! never reads an input it does not use.

mod common;

use bit_blaster::aig::Aig;
use common::{random_system, Rng};
use hw_proof::Concrete;
use ingot4x_isa::concrete::{fetch_addresses_scalar, pack_cases, step_one, Case, CoreState, LANES};
use ingot4x_isa::opcodes::describe;
use ingot4x_isa::step::output_names;
use ingot4x_isa::symbolic::{bit_blast, flatten_batch, flatten_outputs, StepAig, DEFAULT_MAX_ANDS};
use ingot4x_isa::{Defect, Isa, IsaError};

/// The inputs a case would read beyond `byte0` and the state (spec section 2.1).
fn reads(byte0: u8) -> &'static [&'static str] {
    match describe(byte0).mnemonic {
        "JCN" => &["byte1", "test"],
        "FIM" | "JUN" | "JMS" | "ISZ" => &["byte1"],
        "FIN" => &["fin_byte"],
        "SBM" | "RDM" | "RDR" | "ADM" | "RD0" | "RD1" | "RD2" | "RD3" => &["rdata"],
        _ => &[],
    }
}

const OPTIONAL_INPUTS: [&str; 4] = ["byte1", "fin_byte", "rdata", "test"];

fn random_case(rng: &mut Rng, w: usize) -> Case {
    let mut state: CoreState = random_system(rng).core;
    let m = (1u16 << w) - 1;
    state.arch.pc &= m;
    state.arch.stack.iter_mut().for_each(|v| *v &= m);
    state.arch.halted = rng.below(8) == 0;
    state.arch.stack_ptr = rng.below(4) as u8;
    let mut c = Case::new(state, rng.byte());
    (c.byte1, c.fin_byte, c.rdata) = (rng.byte(), rng.byte(), rng.nibble());
    c.test = rng.below(2) as u8;
    c.core_en = rng.below(8) != 0;
    c
}

#[test]
fn the_aig_agrees_with_the_concrete_model_on_random_inputs() {
    let mut rng = Rng(21);
    for w in [8usize, 12] {
        for hlt_enable in [true, false] {
            let isa = Isa::new(w).unwrap().with_hlt_enable(hlt_enable);
            let aig = bit_blast(&isa, None, DEFAULT_MAX_ANDS, None).unwrap();
            println!(
                "W={w} hlt_enable={hlt_enable}: {} AND nodes, {} inputs",
                aig.ands(),
                aig.inputs()
            );
            assert_eq!(aig.width(), w);
            assert!(aig.ands() > 1000 && aig.aig().num_ands() == aig.ands());
            assert_eq!(
                aig.outputs().len(),
                aig.output_widths().iter().sum::<usize>()
            );
            compare(&mut rng, isa, &aig, None, 40);
        }
        for defect in [Defect::PageFromOwnAddress, Defect::TwoSlotStack] {
            let isa = Isa::new(w).unwrap();
            let aig = bit_blast(&isa, None, DEFAULT_MAX_ANDS, Some(defect)).unwrap();
            compare(&mut rng, isa, &aig, Some(defect), 4);
        }
    }
}

fn compare(rng: &mut Rng, isa: Isa, aig: &StepAig, defect: Option<Defect>, batches: usize) {
    for _ in 0..batches {
        let cases: Vec<Case> = (0..LANES).map(|_| random_case(rng, isa.width())).collect();
        let batch = pack_cases(&isa, &cases).unwrap();
        let mut d = Concrete::new();
        let step = isa
            .step_with(
                &mut d,
                &batch.state,
                &batch.byte0,
                &batch.byte1,
                &batch.fin_byte,
                &batch.rdata,
                &batch.test,
                &batch.core_en,
                defect,
            )
            .unwrap();
        let mut expected = flatten_outputs(&step);
        let (a, b) = isa
            .fetch_addresses_with(&mut d, &batch.state, &batch.byte0, &batch.core_en, defect)
            .unwrap();
        expected.extend(a);
        expected.extend(b);
        assert_eq!(aig.simulate(&flatten_batch(&batch)).unwrap(), expected);
    }
}

#[test]
fn a_wrong_shape_or_budget_is_refused() {
    let isa = Isa::new(12).unwrap();
    let aig = bit_blast(&isa, None, DEFAULT_MAX_ANDS, None).unwrap();
    assert!(matches!(aig.simulate(&[0]), Err(IsaError::Shape { .. })));
    assert!(aig.output_field(999).is_empty());
    assert!(matches!(
        bit_blast(&isa, None, 10, None),
        Err(IsaError::Domain(_))
    ));
}

#[test]
fn support_refuses_an_edge_from_outside_the_graph() {
    let aig = bit_blast(&Isa::new(8).unwrap(), Some(0), DEFAULT_MAX_ANDS, None).unwrap();
    let nodes = aig.aig().num_nodes();
    let mut other = Aig::new();
    let far = (0..=nodes)
        .map(|_| other.input())
        .last()
        .expect("at least one input");
    assert_eq!(
        aig.support(&[far]),
        Err(IsaError::ForeignEdge {
            node: far.node(),
            nodes
        })
    );
    // The graph's own edges are still accepted.
    assert!(aig.support(aig.outputs()).is_ok());
}

/// Spec 3.1: `io` and `fetch_addresses` have no `rdata` in their cone, at any `byte0`.
#[test]
fn io_and_fetch_addresses_never_read_rdata() {
    for w in 8..=12 {
        let aig = bit_blast(&Isa::new(w).unwrap(), None, DEFAULT_MAX_ANDS, None).unwrap();
        let io = io_edges(&aig);
        assert!(!io.is_empty());
        assert!(!aig.support(&io).unwrap().contains("rdata"), "W={w}");
        for fetch in aig.fetch_outputs() {
            assert!(!aig.support(fetch).unwrap().contains("rdata"), "W={w}");
        }
        // The check is not vacuous: the next state does read rdata.
        assert!(aig.support(aig.outputs()).unwrap().contains("rdata"));
    }
}

fn io_edges(aig: &StepAig) -> Vec<bit_blaster::aig::Edge> {
    let names = output_names();
    let first = names.iter().position(|&n| n == "exec").unwrap();
    (first..first + 7)
        .flat_map(|i| aig.output_field(i).to_vec())
        .collect()
}

/// Spec 3.1 and 2.1: with `byte0` constant, the next state and `io` read no input the
/// instruction does not.
#[test]
fn no_instruction_reads_an_input_it_does_not_use() {
    for w in [8usize, 12] {
        let isa = Isa::new(w).unwrap();
        let mut included = std::collections::BTreeSet::new();
        for byte0 in 0..=0xFFu8 {
            let aig = bit_blast(&isa, Some(byte0), DEFAULT_MAX_ANDS, None).unwrap();
            let next_fields = 25;
            let mut edges: Vec<_> = (0..next_fields)
                .flat_map(|i| aig.output_field(i).to_vec())
                .collect();
            edges.extend(io_edges(&aig));
            let support = aig.support(&edges).unwrap();
            for input in OPTIONAL_INPUTS {
                if support.contains(input) {
                    assert!(
                        reads(byte0).contains(&input),
                        "W={w} byte {byte0:#04x} reads {input}"
                    );
                    included.insert((describe(byte0).mnemonic, input));
                }
            }
            assert!(!aig.support(&io_edges(&aig)).unwrap().contains("byte1"));
        }
        // Not vacuous: the readers do read.
        for (mnemonic, input) in [
            ("JCN", "byte1"),
            ("JCN", "test"),
            ("FIM", "byte1"),
            ("JUN", "byte1"),
            ("JMS", "byte1"),
            ("ISZ", "byte1"),
            ("FIN", "fin_byte"),
            ("RDM", "rdata"),
            ("ADM", "rdata"),
        ] {
            assert!(
                included.contains(&(mnemonic, input)),
                "W={w} {mnemonic} {input}"
            );
        }
    }
}

/// The same property by changing the unread inputs (a check of the `Concrete` form).
#[test]
fn changing_an_unread_input_changes_nothing() {
    let isa = Isa::new(12).unwrap();
    let mut rng = Rng(22);
    for byte0 in 0..=0xFFu8 {
        for _ in 0..8 {
            let mut base = random_case(&mut rng, 12);
            base.byte0 = byte0;
            let out = step_one(&isa, &base, None).unwrap();
            let used = reads(byte0);
            let mut other = base;
            if !used.contains(&"byte1") {
                other.byte1 = rng.byte();
            }
            if !used.contains(&"fin_byte") {
                other.fin_byte = rng.byte();
            }
            if !used.contains(&"rdata") {
                other.rdata = rng.nibble();
            }
            if !used.contains(&"test") {
                other.test ^= 1;
            }
            assert_eq!(step_one(&isa, &other, None).unwrap(), out, "{byte0:#04x}");
            // io never depends on rdata, even for the readers.
            let mut r = base;
            r.rdata ^= 0xF;
            assert_eq!(step_one(&isa, &r, None).unwrap().io, out.io);
            let f = fetch_addresses_scalar(&isa, &base.state, byte0, base.core_en, None).unwrap();
            assert_eq!(f.0, base.state.arch.pc);
        }
    }
}
