//! # Who caused an event (UI96 section 5.5)
//!
//! A component may treat "a person confirmed" differently from "an agent asked
//! to". That is only worth anything if an agent cannot be recorded as a person,
//! and nobody but the agent surface can record an action as an agent's.
//!
//! ```text
//!   pointer / keys ──► kit ─────────────► sink.dispatch(event, Actor::Person)
//!   agent ──► AgentSurface (stamps) ────► sink.dispatch(event, Actor::Agent(stamp))
//!   agent moves focus, person hits Enter ► sink.dispatch(event, Actor::PersonAtAgentFocus)
//! ```
//!
//! The third line matters because an agent that may move focus chooses **what**
//! a person's keys do. The host marks focus an agent placed, and **every** key
//! activation is `PersonAtAgentFocus` until the person places focus
//! absolutely. A host must never clear the mark on an activation. **An
//! application that needs real confirmation must refuse
//! `PersonAtAgentFocus`**, exactly as it refuses `Agent`.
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
    /// A person's key activation while focus is marked as **agent-placed**:
    /// any such activation, not only the first, until the person places focus
    /// absolutely. Tabbing on does not end it. The key was the person's; the
    /// choice of target may not have been, so this is not a confirmation of
    /// anything. A sink that asks "did a person do this?" by comparing with
    /// [`Actor::Person`] gets "no", which is the safe answer.
    PersonAtAgentFocus,
}

/// The stamp of an application that binds no agent surface. It has no values,
/// so `Actor<NoAgent>` can only be [`Actor::Person`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoAgent {}
