//! # State Machine -- formal automata from DFA to PDA.
//!
//! This crate implements the fundamental computational models from automata
//! theory, the branch of computer science that studies abstract machines:
//!
//! - **[`types`]** -- core types shared by all automata (`TransitionRecord`)
//! - **[`dfa`]** -- Deterministic Finite Automaton (the workhorse)
//! - **[`nfa`]** -- Non-deterministic Finite Automaton with epsilon transitions
//! - **[`mod@minimize`]** -- Hopcroft's DFA minimization algorithm
//! - **[`pda`]** -- Pushdown Automaton (finite automaton + stack)
//! - **[`modal`]** -- Modal State Machine (multiple DFA sub-machines with mode switching)
//! - **[`transducer`]** -- ordered effectful state machines for tokenizers
//! - **[`table`]** -- compiled, `no_std` tables for event-driven control machines
//! - **[`analysis`]** -- completeness checks and diagrams for transducers
//!
//! ## The Chomsky Hierarchy
//!
//! ```text
//!     Regular languages    <  Context-free languages  <  Context-sensitive  <  RE
//!     (DFA/NFA)               (PDA)                      (LBA)               (TM)
//! ```
//!
//! This crate covers the first two levels: DFA/NFA for regular languages,
//! and PDA for context-free languages.  It also exposes wider primitives such
//! as modal machines and effectful transducers so tokenizer-style runtimes can
//! share the same state-machine foundation instead of forcing every problem
//! into a recognition-only automaton.
//!
//! ## Connection to the coding-adventures stack
//!
//! The 2-bit branch predictor (D02) is a DFA. The CPU pipeline (D04) is a
//! linear DFA. Regex engines convert patterns to NFAs, then to DFAs via subset
//! construction. Parsers use PDAs. HTML tokenizers use modal state machines.

#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

pub mod names;
pub mod table;

#[cfg(feature = "std")]
pub mod analysis;
#[cfg(feature = "std")]
pub mod definitions;
#[cfg(feature = "std")]
pub mod dfa;
#[cfg(feature = "std")]
pub mod minimize;
#[cfg(feature = "std")]
pub mod modal;
#[cfg(feature = "std")]
pub mod nfa;
#[cfg(feature = "std")]
pub mod pda;
#[cfg(feature = "std")]
pub mod transducer;
#[cfg(feature = "std")]
pub mod types;

#[cfg(feature = "std")]
pub use definitions::{
    FixtureDefinition, GuardDefinition, InputDefinition, MachineKind, MatcherDefinition,
    RefusalDefinition, RegisterDefinition, StateDefinition, StateMachineDefinition,
    TokenDefinition, TransitionDefinition,
};
#[cfg(feature = "std")]
pub use dfa::DFA;
#[cfg(feature = "std")]
pub use minimize::minimize;
#[cfg(feature = "std")]
pub use modal::{ModalStateMachine, ModeTransitionRecord};
#[cfg(feature = "std")]
pub use nfa::{EPSILON, NFA};
#[cfg(feature = "std")]
pub use pda::{PDATraceEntry, PDATransition, PushdownAutomaton};
#[cfg(feature = "std")]
pub use transducer::{
    EffectfulInput, EffectfulMatcher, EffectfulStateMachine, EffectfulStep, EffectfulTransition,
    ANY_INPUT, END_INPUT,
};
#[cfg(feature = "std")]
pub use types::*;
