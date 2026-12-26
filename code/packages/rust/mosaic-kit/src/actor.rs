//! # Who caused an event (UI96 section 5.5)
//!
//! A component may treat "a person confirmed" differently from "an agent asked
//! to". That is only worth anything if an agent cannot be recorded as a person,
//! and nobody but the agent surface can record an action as an agent's.
//!
//! ```text
//!   pointer / keys ──► kit ─────────────► sink.dispatch(event, Actor::Person)
//!   agent ──► AgentSurface (stamps) ────► sink.dispatch(event, Actor::Agent(stamp))
//! ```
//!
//! ## Why the stamp is a type parameter
//!
//! Rust has no "only that other crate may construct this". What it has is a
//! private field: a struct with one can be built only by the crate that
//! declares it. So the *stamp* is declared by the agent surface
//! (`mosaic_agent::AgentStamp`), and this crate only leaves a hole for it, `A`.
//!
//! | Code | Can it make `Actor::Person`? | Can it make `Actor::Agent(stamp)`? |
//! |---|---|---|
//! | a kit's press path, generic over `A` | yes | no: it has no `A` to put there |
//! | the agent surface | yes (its own code never does) | yes |
//! | an agent, or an agent transport | never calls a sink at all | no: the stamp's fields are private |
//!
//! The sink receives the actor **by reference**, and the surface's stamp is not
//! `Clone`, so it cannot be kept and replayed later.
//!
//! This is a guard against wiring mistakes and against a caller saying who it
//! is. It is not a sandbox: host code in the same process can choose a sink
//! type of its own, and is trusted anyway.

/// Who caused an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Actor<A> {
    /// A person, through a pointer or a keyboard.
    Person,
    /// An agent, through the agent surface, with that surface's stamp.
    Agent(A),
}

/// The stamp of an application that binds no agent surface. It has no values,
/// so `Actor<NoAgent>` can only be [`Actor::Person`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoAgent {}
