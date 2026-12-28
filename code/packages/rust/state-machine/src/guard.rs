//! Guards, and the errors an effectful state machine reports while being built
//! or stepped.
//!
//! # What a guard is
//!
//! A transition may carry a **guard**: a name that means "and only if ...".
//!
//! ```text
//!   in_name  --'>'-->  data      when end_tag_is_appropriate
//!   in_name  --'>'-->  in_name   (no guard: the fallback)
//! ```
//!
//! The matcher (`'>'`) looks at the input.  The guard looks at something the
//! state machine does not hold, such as the tag name a lexer has collected so
//! far.  So the machine cannot answer it, and the answer is **injected**: the
//! caller hands in a [`GuardEvaluator`].  There is no global registry and no
//! default evaluator.
//!
//! | evaluator says | what happens                                          |
//! |----------------|-------------------------------------------------------|
//! | `Ok(true)`     | this transition fires                                 |
//! | `Ok(false)`    | it does not; the next matching transition is tried    |
//! | `Err(_)`       | the whole step fails; nothing fires, not even a later |
//! |                | unguarded fallback                                    |
//!
//! With no evaluator at all, a guarded machine cannot be built
//! ([`EffectfulError::UnevaluatedGuard`]).  A guard that silently counted as
//! "yes" would turn a rule meant to block something into one that allows it.

use std::fmt;
use std::panic::RefUnwindSafe;
use std::sync::Arc;

use crate::transducer::EffectfulInput;

/// What a guard is told about the step it is deciding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuardContext<'a> {
    /// The current state, which is the transition's source.
    pub state: &'a str,
    /// The event being processed, or the end-of-input sentinel.
    pub input: EffectfulInput<'a>,
    /// The state the transition would enter.
    pub target: &'a str,
}

/// An evaluator could not decide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardError {
    /// Why not.
    pub message: String,
}

impl GuardError {
    /// Describe why a guard could not be decided.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for GuardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for GuardError {}

/// Decides named guards.  Implement this on whatever holds the context the
/// guards ask about.
///
/// The supertraits keep [`crate::EffectfulStateMachine`] `Send`, `Sync` and
/// unwind-safe, as it was before it could hold an evaluator.  State that
/// changes between steps belongs behind a `Mutex` or an atomic.
pub trait GuardEvaluator: Send + Sync + RefUnwindSafe {
    /// Is the guard named `guard` satisfied for this step?
    ///
    /// Implementations should return `Err` for a name they do not know, not
    /// guess.
    fn evaluate(&self, guard: &str, context: &GuardContext<'_>) -> Result<bool, GuardError>;
}

/// The evaluator slot inside a machine.  A wrapper so the machine can keep
/// deriving `Debug` and `Clone`; a clone shares the evaluator.
#[derive(Clone)]
pub(crate) struct InjectedGuards(pub(crate) Arc<dyn GuardEvaluator>);

impl fmt::Debug for InjectedGuards {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("GuardEvaluator")
    }
}

/// Why an effectful state machine could not be built, or could not decide a
/// guard.
///
/// It converts into `String`, so `?` keeps working in code whose errors are
/// strings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EffectfulError {
    /// A structural problem with the states, alphabet or definition.
    Invalid(String),
    /// A transition is guarded and no evaluator was supplied.
    UnevaluatedGuard {
        /// Source state of the guarded transition.
        state: String,
        /// The guard's name.
        guard: String,
    },
    /// A definition's transition names a guard the definition never declared.
    UndeclaredGuard {
        /// Source state of the guarded transition.
        state: String,
        /// The guard's name.
        guard: String,
    },
    /// A range whose start is above its end can never match.
    ReversedRange {
        /// Source state of the transition.
        state: String,
        /// Lower bound as written.
        start: char,
        /// Upper bound as written.
        end: char,
    },
    /// A one-of set with no members can never match.
    EmptyOneOf {
        /// Source state of the transition.
        state: String,
    },
    /// The evaluator returned an error while the machine was stepping.
    GuardFailed {
        /// Source state of the guarded transition.
        state: String,
        /// The guard's name.
        guard: String,
        /// What the evaluator said.
        error: GuardError,
    },
}

impl fmt::Display for EffectfulError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(message) => f.write_str(message),
            Self::UnevaluatedGuard { state, guard } => write!(
                f,
                "Transition from '{state}' is guarded by '{guard}' but no guard evaluator was supplied"
            ),
            Self::UndeclaredGuard { state, guard } => write!(
                f,
                "Transition from '{state}' is guarded by undeclared guard '{guard}'"
            ),
            Self::ReversedRange { state, start, end } => write!(
                f,
                "Transition from '{state}' has reversed range {start:?}..={end:?}, which matches nothing"
            ),
            Self::EmptyOneOf { state } => write!(
                f,
                "Transition from '{state}' has an empty one-of set, which matches nothing"
            ),
            Self::GuardFailed {
                state,
                guard,
                error,
            } => write!(f, "Guard '{guard}' on transition from '{state}' failed: {error}"),
        }
    }
}

impl std::error::Error for EffectfulError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::GuardFailed { error, .. } => Some(error),
            _ => None,
        }
    }
}

impl From<EffectfulError> for String {
    fn from(error: EffectfulError) -> Self {
        error.to_string()
    }
}
