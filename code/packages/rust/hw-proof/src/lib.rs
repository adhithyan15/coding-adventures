//! # hw-proof: the chip-generic hardware-proof engine
//!
//! VER18 (`code/specs/VER18-hardware-proofs.md`) turns "this netlist implements that
//! specification" into a SAT question and keeps the discipline that makes the answer
//! evidence: a miter built from the transition itself, one assumption-free CNF per
//! obligation, a DRAT certificate checked by an independent checker under fixed limits, a
//! mandatory control that must come back SAT, and byte-for-byte reproducible receipts. This
//! crate is that engine. It has **no chip names in it**: a chip is a sibling program that
//! supplies netlists, specifications and ids.
//!
//! **Slice 1** covers `comb-equiv` (VER18 5.1) and `step-equiv` (5.2) with the enumeration,
//! controls, non-vacuity and receipts around them. **Slice 2** adds `reset`
//! (5.3, first form), `invariant` (5.5, 1-induction over a conjunct set), `bmc(N)` and the
//! citation closure of 8.8: see `induct` for how a transition obligation is built and `receipt`
//! for how a citing row is admitted. **Slice 3** (this version) adds `refine` (5.6, the
//! variable-cycle refinement of a specification [`Machine`] by `K` clocks of the netlist) and the
//! second form of `reset` (5.3) that it cites: see `refine` for the vocabulary and `refine_prove`
//! for the obligations. The README lists what is pending (the case split of 11.2).
//!
//! ```text
//!   hnl-flat FlatNetlist --hnl-aig--> CutAig              spec written once: BvDomain
//!                                       |                        |
//!                                       +--------+---------------+
//!                                                v
//!    domain  (Concrete lanes | Symbolic edges)    eval   (replay, 64 lanes)
//!    claim   (Spec, Pred, Claim)                 enumerate (every pattern, 64 at a time)
//!    miter   (Bad from the transition, Env/Inv cones checked)
//!    solve   (cdcl-sat under a conflict budget, drat-check under Limits::default())
//!    induct  (reset / invariant / bmc obligations: one CNF each, replayed on two engines)
//!    refine  (Machine, AbsMap, Refinement)  refine_prove (K-clock unroll, (a) (b) (b') (c) (d))
//!    mutate + control  (sabotage: must be SAT, must replay)
//!    sweep   (every single-cell mutant: killed, or equivalent under Env/Inv with a DRAT certificate)
//!    prove   (all of it, fail closed)            receipt (rows, labels, gen, check)
//! ```
//!
//! ## A whole proof in a page
//!
//! ```
//! use hw_proof::{prove, BvDomain, Claim, Limits, Spec, SpecIo, SpecOut};
//! use hnl_flat::{read, Limits as ReadLimits};
//!
//! // A 2-bit half adder: inputs a (1 bit), b (1 bit); outputs s = a^b, c = a&b.
//! let net = read(
//!     b"hnlf 1 ha 2 2 2 2 0 2 0\ni a 1\ni b 1\no s 1 4\no c 1 5\nc XOR2 2 3\nc AND2 2 3\nend\n",
//!     &ReadLimits::default(),
//! )?;
//!
//! struct HalfAdder;
//! impl Spec for HalfAdder {
//!     fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
//!         // The specification is the integer sum a + b, written in the other style.
//!         let zero = d.constant(1, 0);
//!         let a = d.concat(&zero, &io.inputs[0]);
//!         let b = d.concat(&zero, &io.inputs[1]);
//!         let sum = d.add(&a, &b);
//!         let s = d.bit(&sum, 0);
//!         let c = d.bit(&sum, 1);
//!         SpecOut { outputs: vec![s, c], next: None }
//!     }
//! }
//!
//! // A native-integer form of the same specification (VER18 7.5). With it the run also
//! // emits a `domain: full` row; without it only the `/miter` row is emitted.
//! let claim = Claim::comb("gate/demo/ha", "half adder, sum of two bits", &HalfAdder)
//!     .with_native(|io| {
//!         let t = io.inputs[0] + io.inputs[1];
//!         hw_proof::NativeOut { outputs: vec![t & 1, t >> 1], next: 0 }
//!     });
//! let report = prove(&claim, &net, &Limits::default())?;
//! assert_eq!(report.rows.len(), 2); // gate/demo/ha/miter and gate/demo/ha/exhaustive
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! ## What the crate promises
//!
//! * **Fail closed.** The only way to a receipt row is UNSAT with an accepted DRAT (and an
//!   enumeration that agrees, and controls that are SAT and replay). SAT, `Unknown`, a
//!   rejected or over-budget proof, a vacuous constraint set and a failed control are all
//!   errors; none is a pass.
//! * **Honest ceiling.** Nothing here says more than `checked` (or `exhaustive` for a full
//!   enumeration); `labels` has a test that no label uses a forbidden word.
//! * **Total on hostile values.** No `unwrap`/`expect`/index on input-sized data; every
//!   allocation and loop is bounded by [`Limits`] (README audit tables).
//! * **Deterministic.** Same inputs, same CNF digest, same receipt bytes.
//! * `#![forbid(unsafe_code)]`; six in-repository dependencies, no third-party crate.

#![forbid(unsafe_code)]

pub mod adequacy;
pub mod boundary;
pub mod brick;
pub mod capabilities;
pub mod claim;
pub mod control;
pub mod domain;
pub mod enumerate;
pub mod error;
pub(crate) mod eval;
pub(crate) mod induct;
pub mod labels;
pub mod limits;
pub(crate) mod miter;
pub mod mutant;
pub mod mutate;
pub mod prove;
pub mod receipt;
pub mod refine;
pub(crate) mod refine_prove;
pub mod solve;
pub mod sweep;
pub mod system;
pub mod vacuity;

pub use adequacy::{
    judge_mutant, justify, sample, ClaimDetector, Counts, Detector, Full, Justification,
    JustifyCtx, KillMethod, LockstepCfg, MutantResult, Outcome, Quick, TargetReport,
};
pub use boundary::{
    check_async_controls, check_boundary, check_single_clock, BoundaryRefusal, BoundaryReport,
};
pub use brick::{BrickError, BrickKind, BrickSpec, BrickTag, CiteLine, ClaimLine};
pub use capabilities::PureCapabilities;
pub use claim::{Claim, Kind, NativeIo, NativeOut, Pred, PredicateClaim, Spec, SpecIo, SpecOut};
pub use domain::{BvDomain, Concrete, DomainFault, Lanes, Symbolic, MAX_WIDTH};
pub use error::{Code, Counterexample, Failure};
pub use limits::Limits;
pub use mutant::{apply as apply_mutant, mutants, Mutant};
pub use mutate::Mutation;
pub use prove::{
    calibrate, obligation_aigs, obligation_cnf, prove, prove_system, Calibration, ObligationAig,
    Report, RowEvidence, Uncommitted,
};
pub use receipt::{
    check, closure, compare, gen, rung_of, rungs, Closure, Generated, Job, Refusal, Row, RowKind,
    Rung,
};
pub use refine::{AbsMap, FieldDef, Machine, Refinement};
pub use system::{
    ClockRun, Control, ControlScope, Form, NetlistSystem, Replay, SystemIdentity, SystemRules,
    Transition, TransitionParts, TransitionSystem,
};
pub use vacuity::{invariant_vacuity, lockstep, start_set, InvariantVacuity, LockstepResult};
