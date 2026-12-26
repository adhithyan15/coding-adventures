//! # `miter`: one shared set of inputs, two circuits, one question
//!
//! ```text
//!   inputs:  pc[12] acc[4] cy r0..r15[4] stack0..2[12] sp[2] halted   byte0[8] byte1[8] test
//!                 |                                                        |
//!        ingot4_isa::Isa::step (hw_proof::Symbolic)        the Warrant models (warrant-bitblast)
//!                 |                                                        |
//!                 +-------- XOR, output by output, then OR ----------------+
//!                                          = differ
//!   CNF:  premise AND differ         UNSAT: no input in the class separates the two
//! ```
//!
//! Each row also solves `premise` alone and requires SAT, so a row cannot pass because its
//! premise is empty.

use crate::doc::MACHINE;
use crate::wiring::{lower_step, Fields};
use crate::Error;
use bit_blaster::aig::{Aig, Edge};
use bit_blaster::bv::BitVec;
use bit_blaster::tseitin::Tseitin;
use cdcl_sat::Cnf;
use coding_adventures_warrant_grammar::checker::CheckedWarrantModule;
use coding_adventures_warrant_grammar::parser::WarrantFile;
use hw_proof::solve::{judge, solve_cnf, Judged, Verdict};
use hw_proof::{Limits, Symbolic};
use ingot4_isa::state::{field_widths, FIELD_NAMES};
use ingot4_isa::{opcodes, Defect, Isa, State};
use warrant_bitblast::{lower, AigBackend, Backend, LowerLimits};

/// The PC and stack-slot width: the architectural 4004 address (VER04y decision 11).
pub const WIDTH: usize = 12;
/// AND-gate budget of the shared graph.
const MAX_ANDS: u64 = 1 << 18;

/// The names of the compared outputs that are not state fields, with the Warrant model that
/// computes each and the input names it takes.
const EXTRAS: [(&str, &str, &[&str]); 4] = [
    ("consumed", "isa_consumed", &["halted", "byte0"]),
    ("clocks", "isa_clocks", &["halted", "byte0"]),
    ("done_1", "isa_done1", &["halted", "byte0"]),
    ("fetch2", "isa_fetch2", &["halted", "pc"]),
];

/// Both circuits over one set of inputs.
pub struct Miter {
    aig: Aig,
    /// Input groups in AIG input order: the 24 state fields, `byte0`, `byte1`, `test`.
    inputs: Vec<(String, BitVec)>,
    /// Per compared output: name, the Warrant bits, the Rust bits.
    outputs: Vec<(String, BitVec, BitVec)>,
}

impl Miter {
    /// The names of the compared outputs, in order.
    pub fn output_names(&self) -> Vec<&str> {
        self.outputs.iter().map(|(n, _, _)| n.as_str()).collect()
    }

    fn input(&self, name: &str) -> Result<&BitVec, Error> {
        self.inputs
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v)
            .ok_or_else(|| Error::Encode(format!("no input `{name}`")))
    }

    /// Build both sides. `defect` breaks one rule of the Rust model (used to show the miter
    /// can see a difference); `None` is the healthy model.
    pub fn build(
        file: &WarrantFile<'_>,
        checked: &CheckedWarrantModule,
        defect: Option<Defect>,
    ) -> Result<Miter, Error> {
        let enc = |e: ingot4_isa::IsaError| Error::Encode(format!("{e}"));
        let mut aig = Aig::new();
        let mut inputs: Vec<(String, BitVec)> = Vec::new();
        for (name, width) in FIELD_NAMES.iter().zip(field_widths(WIDTH)) {
            inputs.push((name.to_string(), BitVec::input(&mut aig, width)));
        }
        for (name, width) in [("byte0", 8), ("byte1", 8), ("test", 1)] {
            inputs.push((name.to_string(), BitVec::input(&mut aig, width)));
        }

        // The Rust side: the model itself, run over AIG edges.
        let fields: Vec<BitVec> = inputs[..FIELD_NAMES.len()]
            .iter()
            .map(|(_, v)| v.clone())
            .collect();
        let state = State::from_fields(fields).map_err(enc)?;
        let isa = Isa::new(WIDTH).map_err(enc)?;
        let [b0, b1, test] = [24, 25, 26].map(|i: usize| inputs[i].1.clone());
        let mut d = Symbolic::new(aig, 1 << 18);
        let step = isa
            .step_with(&mut d, &state, &b0, &b1, &test, defect)
            .map_err(enc)?;
        let (_, fetch2) = isa.fetch_addresses(&mut d, &state).map_err(enc)?;
        let mut rust: Vec<BitVec> = step.next.fields().into_iter().cloned().collect();
        rust.extend([step.consumed, step.clocks, step.done_1, fetch2]);

        // The Warrant side, in the same graph.
        let mut b = AigBackend::with_aig(d.into_aig(), MAX_ANDS);
        let state_in: Fields<BitVec> = inputs[..FIELD_NAMES.len()].to_vec();
        let input_in: Fields<BitVec> = vec![
            ("b1".to_string(), b0),
            ("b2".to_string(), b1),
            ("test".to_string(), test),
        ];
        let next = lower_step(&mut b, file, checked, MACHINE, &state_in, &input_in)?;
        let mut warrant: Vec<(String, BitVec)> = next;
        for (name, model, args) in EXTRAS {
            let mut values = Vec::with_capacity(args.len());
            for a in args {
                let found = inputs.iter().find(|(n, _)| n == a);
                values.push(
                    found
                        .ok_or_else(|| Error::Encode(format!("no input `{a}`")))?
                        .1
                        .clone(),
                );
            }
            let v = lower(
                &mut b,
                file,
                checked,
                model,
                &values,
                LowerLimits::default(),
            )
            .map_err(|e| Error::Encode(format!("{e}")))?;
            warrant.push((name.to_string(), v));
        }
        if warrant.len() != rust.len() {
            return Err(Error::Encode("the two sides differ in outputs".into()));
        }
        let mut outputs = Vec::with_capacity(rust.len());
        for ((name, w), r) in warrant.into_iter().zip(rust) {
            if b.width(&w) as usize != r.width() {
                return Err(Error::Encode(format!("output {name} differs in width")));
            }
            outputs.push((name, w, r));
        }
        Ok(Miter {
            aig: b.into_aig(),
            inputs,
            outputs,
        })
    }

    /// The edge "some output differs".
    fn differ(&mut self) -> Edge {
        let mut bits = Vec::new();
        for (_, w, r) in &self.outputs {
            for (&a, &b) in w.bits.iter().zip(&r.bits) {
                bits.push(self.aig.xor(a, b));
            }
        }
        self.aig.or_all(&bits)
    }

    /// The premise edge of a class.
    pub fn premise(&mut self, class: &Class) -> Result<Edge, Error> {
        let halted = self.input("halted")?.bits[0];
        let byte0 = self.input("byte0")?.clone();
        Ok(match &class.bytes {
            Premise::Any => Edge::TRUE,
            Premise::Halted => halted,
            Premise::Running(bytes) => {
                let mut hits = Vec::with_capacity(bytes.len());
                for &k in bytes {
                    let c = BitVec::constant(8, u128::from(k));
                    let mut eq = Vec::with_capacity(8);
                    for (&a, &b) in byte0.bits.iter().zip(&c.bits) {
                        eq.push(self.aig.xnor(a, b));
                    }
                    hits.push(self.aig.and_all(&eq));
                }
                let any = self.aig.or_all(&hits);
                self.aig.and(!halted, any)
            }
        })
    }

    /// The CNF asserting every edge of `edges`, and the encoder that made it.
    fn cnf(&self, edges: &[Edge]) -> (Cnf, Tseitin) {
        let mut cnf = Cnf::new(0);
        let mut t = Tseitin::new();
        for &e in edges {
            t.assert_true(&self.aig, e, &mut cnf);
        }
        // Encode every input so that a model always decodes to a whole case.
        for i in 0..self.aig.num_inputs() {
            if let Some(edge) = self.aig.input_edge(i) {
                t.lit(&self.aig, edge, &mut cnf);
            }
        }
        (cnf, t)
    }

    /// The value of every input group under a solver model.
    fn decode(&self, t: &Tseitin, model: &[bool]) -> Vec<(String, u32)> {
        let mut at = 0;
        self.inputs
            .iter()
            .map(|(name, bits)| {
                let mut v = 0u32;
                for i in 0..bits.width() {
                    if t.input_value(&self.aig, at + i, model) == Some(true) {
                        v |= 1 << i;
                    }
                }
                at += bits.width();
                (name.clone(), v)
            })
            .collect()
    }

    /// Ask whether some input of `class` separates the two sides.
    pub fn solve(&mut self, class: &Class, limits: &Limits) -> Result<Outcome, Error> {
        let premise = self.premise(class)?;
        let differ = self.differ();
        let fail = |e: hw_proof::Failure| Error::Solve(format!("{}: {e}", class.name));

        let (cnf, _) = self.cnf(&[premise]);
        match solve_cnf(&cnf, limits.max_conflicts, false).verdict {
            Verdict::Sat(_) => {}
            other => {
                return Err(Error::Solve(format!(
                    "{}: the premise was not shown satisfiable ({})",
                    class.name,
                    if other == Verdict::Unsat {
                        "it is empty"
                    } else {
                        "no verdict within the conflict budget"
                    }
                )));
            }
        }

        let (cnf, t) = self.cnf(&[premise, differ]);
        let out = solve_cnf(&cnf, limits.max_conflicts, true);
        Ok(match judge(&cnf, &out, limits).map_err(fail)? {
            Judged::Holds(ev) => Outcome::Same(Evidence {
                vars: cnf.num_vars,
                clauses: cnf.clauses.len(),
                conflicts: ev.conflicts,
                check_work: ev.check_work,
                certificate: ev.certificate,
            }),
            Judged::Model(model) => Outcome::Differ(self.decode(&t, &model)),
        })
    }
}

/// What a row's solve found.
#[derive(Debug)]
pub enum Outcome {
    /// UNSAT with accepted certificates.
    Same(Evidence),
    /// A satisfying assignment: the value of every input group.
    Differ(Vec<(String, u32)>),
}

/// The committed facts of an accepted proof.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evidence {
    /// CNF variables.
    pub vars: usize,
    /// CNF clauses.
    pub clauses: usize,
    /// Solver conflicts.
    pub conflicts: u64,
    /// `drat-check` work.
    pub check_work: u64,
    /// SHA-256 over the CNF and the DRAT text (VER18 6.3).
    pub certificate: String,
}

/// Which inputs a row quantifies over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Premise {
    /// Every input.
    Any,
    /// `halted` is set.
    Halted,
    /// Not halted, and `byte0` is one of these.
    Running(Vec<u8>),
}

/// One row of the receipt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Class {
    /// The mnemonic, `UNDEFINED`, `HALTED` or `ALL`.
    pub name: String,
    /// Its premise.
    pub bytes: Premise,
}

/// `ALL`, then the 21 mnemonics in order of their first byte, `UNDEFINED` and `HALTED`.
///
/// Which byte belongs where comes from `ingot4_isa::opcodes`, a table written apart from the
/// step function. The premises are bookkeeping: `ALL` covers every input whatever they say.
pub fn classes() -> Vec<Class> {
    let mut named: Vec<(&str, Vec<u8>)> = Vec::new();
    let mut undefined = Vec::new();
    for b in 0..=255u8 {
        match opcodes::decode(b) {
            Some(op) => match named.iter_mut().find(|(n, _)| *n == op.mnemonic) {
                Some((_, bytes)) => bytes.push(b),
                None => named.push((op.mnemonic, vec![b])),
            },
            None => undefined.push(b),
        }
    }
    let class = |name: &str, bytes| Class {
        name: name.to_string(),
        bytes,
    };
    let mut out = vec![class("ALL", Premise::Any)];
    out.extend(
        named
            .into_iter()
            .map(|(n, bytes)| class(n, Premise::Running(bytes))),
    );
    out.push(class("UNDEFINED", Premise::Running(undefined)));
    out.push(class("HALTED", Premise::Halted));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A premise that no input meets must fail the row, not let it pass.
    #[test]
    fn an_empty_premise_is_an_error() {
        let empty = Class {
            name: "EMPTY".into(),
            bytes: Premise::Running(Vec::new()),
        };
        let e = crate::doc::with_doc(crate::doc::SOURCE, |file, checked| {
            Miter::build(file, checked, None)?.solve(&empty, &Limits::ROUTE)
        })
        .unwrap_err();
        assert!(e.to_string().contains("it is empty"), "{e}");
    }

    #[test]
    fn the_classes_partition_every_byte_and_halted_state() {
        let all = classes();
        assert_eq!(all.len(), 1 + 21 + 2);
        for halted in [false, true] {
            for byte in 0..=255u8 {
                let n = all
                    .iter()
                    .filter(|c| match &c.bytes {
                        Premise::Any => false,
                        Premise::Halted => halted,
                        Premise::Running(b) => !halted && b.contains(&byte),
                    })
                    .count();
                assert_eq!(n, 1, "byte {byte:#04x} halted {halted}");
            }
        }
    }
}
