//! # ingotg1-lockstep
//!
//! The per-clock, 4-lane **lock-step harness** of Ingot-G1 (GPU00 slice G1-08,
//! `code/specs/GPU00-ingot-g1.md` sections 7 and 9). It runs four descriptions of the lane
//! state (two of everything else, see "Honest status") over the same stimulus and stops at the
//! first clock where any of them disagrees:
//!
//! ```text
//!   (a) closed form    C(x, y, f), hand-written integers           ingotg1_isa::reference
//!   (b) ISA model      lane_step on the concrete domain            ingotg1_isa::step / concrete
//!   (d) plain interp   u8 arithmetic, one byte at a time           ingotg1_isa::interp
//!   (c) the netlist    build_top on the HNL simulator              ingotg1_netlist::TopGpu
//!
//!                  stimulus: up to 64 scenarios per pass (one per simulator lane)
//!        +---------------------------+--------------------------+
//!        |                           |                          |
//!   Reference::build           Reference::check            mutation::sweep
//!   (b) = (d) every field      (c) = reference on all 229   one wrong cell at a time:
//!   (b) = (a) every clean      flops and the 3 pin words    does the check notice?
//!   pixel                      every clock, reset included
//!   (the mirror fetches `ir` from the unrotated image; the netlist's ROM is the rotated one)
//! ```
//!
//! ## Why this is not `cpu-lockstep`
//!
//! `cpu-lockstep` is shaped around one retired instruction per step, one accumulator, sixteen
//! registers and a return stack (`ArchState` of Ingot-4). Ingot-G1 retires
//! one byte on *every* clock into **four** lanes, has a mask, no accumulator and no stack, and the
//! thing that must be compared is the **pin word per clock**, not a trace row per instruction.
//! The spec (section 3.4) says so and defers generalising `cpu-lockstep` to Ingot-8, where a
//! second user pays for it. What is reused is the *shape*: the same first-divergence report
//! (clock, field, expected and got, the side each came from, the context) and the same
//! single-cell mutation hook.
//!
//! ## The three things Ingot-4 learned (and are built in)
//!
//! `lessons.d/a-lock-step-that-reads-only-flip-flop-state-never-sees-faults.md` found that a
//! lock-step reading only flop state killed 58% of mutants. So here:
//!
//! * **Pins every clock.** `uo_out`, `uio_out` and `uio_oe` are compared on every clock, besides
//!   every flop. (Six sweep mutants are first caught, in the run phase, by a pin with every flop
//!   still right; 31 more are booked under the reset check, which sees flops and pins alike.)
//! * **Dirty state.** Registers are not cleared per group (spec 2.5), so scenarios start from
//!   random `r0..r3`, `moff`, `c`, `d`, `done` and `ir`, and the twelve flops outside the array
//!   (the six colour registers, `hs`, `vs`, `grp`, `frm`, `hold_a`, `hold_s`)
//!   ([`scenario::Scenario::dirty`]). 53 of the 1,223 lane-0 and front-end mutants survive a
//!   clean-only run.
//! * **Entered by reset.** [`corpus::reset_entry`] releases reset and loads nothing, so the
//!   start-up exception of spec 4.6 (the first 32 pixels of line 0) is executed.
//! * **Past `END`.** The goldens are zero-padded after `END`, which hides a gate that fails to
//!   freeze the lanes. [`corpus::past_end`] follows `END` with live code; eight mutants that the
//!   zero-padded goldens miss die on it.
//! * **Reset.** Every check first scrambles all 229 flops and asserts `rst_n`: a flop that
//!   ignores its reset ([`mutation::Fault::DropReset`]) is caught at clock 0.
//!
//! ## Example
//!
//! ```
//! use ingotg1_isa::reference::Golden;
//! use ingotg1_lockstep::corpus::golden_line;
//! use ingotg1_lockstep::scenario::Batch;
//! use ingotg1_lockstep::{corpus, Reference};
//! use ingotg1_netlist::build_top;
//!
//! // S6 (the split with a divergent boundary) on line 100 of frame 3, from a dirty chip.
//! let s6 = golden_line(Golden::S6, 100, 3, Some(42));
//! let reference = Reference::build(Batch::new(vec![s6], corpus::LINE_RUN, 1)?)?;
//! assert!(reference.closed_form_pixels() > 600, "the closed form was compared per pixel");
//!
//! // The healthy chip agrees with all four sides on every flop and pin of every clock...
//! let chip = build_top(4, 8)?;
//! assert_eq!(reference.check(&chip)?, None);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! ## Module map
//!
//! | module | what it holds |
//! |---|---|
//! | [`beam`] | the VGA position and what the shader array is told about it (spec 4.1, 4.6) |
//! | [`mirror`] | one scenario's whole chip state, stepped by the model and the interpreter |
//! | [`scenario`] | [`scenario::Scenario`], [`scenario::Batch`], hold, dirty starts |
//! | [`corpus`] | acceptance, past-`END`, random and directed-timing stimulus |
//! | [`mod@reference`] | [`Reference`]: the trace, and the per-clock comparison with the netlist |
//! | [`report`] | [`Divergence`]: the first-divergence report |
//! | [`mutation`] | the single-cell fault plan, `with_mutation`, `sweep` |
//! | [`classify`] | explaining survivors: constant no-op, dead logic, equivalent on probes |
//!
//! ## Honest status
//!
//! The words are the evidence ladder of the spec: runs are **tested**; nothing here is `checked`
//! by a solver.
//!
//! * "Four independent descriptions" holds for the **lane state** (`r0..r3`, `moff`, `c`, `d`,
//!   `done`): the closed form (on clean pixels), the ISA model, the plain interpreter and the
//!   netlist. The beam, `ir`, `grp`, `frm`, `hold`, the sync strobes, the colour registers and
//!   the pins have two descriptions: the mirror and the netlist.
//! * The model and the interpreter share `ingotg1_isa::opcodes::decode`, so the decode table is
//!   one description, checked against the netlist only. The ROM rotation is not shared: the
//!   mirror indexes the unrotated image, the netlist runs `rom_image()`.
//! * `MOV`, `SUB`, `SHL`, `RDS LANE` and the reserved no-op range appear in no golden: they are
//!   compared model = interpreter = netlist (every byte in [`corpus::opcode_tour`]), never
//!   against the closed form.
//! * The probes of [`classify`]: the **timing probe** is one tick from each of the 420,000 beam
//!   positions at three fixed variants (exhaustive over the positions only); the **decode probe**
//!   is sampled (tested). Each equivalence also has a hand argument in `tests/sweep.rs`.
//! * The mutation model is **single-cell output faults** (dual, invert, stuck-at, swapped mux
//!   inputs, dropped reset): "99.11%" means 99.11% of the cell-output faults of this plan, not of
//!   input-pin (fanout-branch) faults or multiple faults.
//! * Only `build_top(4, 8)` is covered.

#![forbid(unsafe_code)]

pub mod beam;
/// The sealed capability witness generated from `required_capabilities.json`
/// (no capabilities: the library is pure). Needed by the effect certificate.
pub mod capabilities;
pub mod classify;
pub mod corpus;
pub mod error;
pub mod mirror;
pub mod mutation;
pub mod reference;
pub mod report;
pub mod rng;
pub mod scenario;

pub use error::LockstepError;
pub use reference::{Layout, Reference};
pub use report::{Divergence, Kind, Phase, Side};
