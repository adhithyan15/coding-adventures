//! # Diagnostics of the bit-blaster: `W0812` and `W0813` (VER04w 4.4, 8.4, 12)
//!
//! Two codes belong to this crate.  Everything that can go wrong *before* a model
//! reaches here (a bad width, a mixed-width `+`, a profile violation) is the
//! checker's business (`W0301`, `W0808` to `W0811`), and everything about running a
//! document is the evaluator's (`W0703`).  The bit-blaster adds exactly two:
//!
//! ```text
//!   W0812  not bit-blastable   the model leaves the Bool / Bits fragment (8.4)
//!   W0813  budget exhausted    AND gates, input bits, lowering nodes or lowering depth
//! ```
//!
//! ## Where the codes are declared
//!
//! `warrant-grammar` keeps one `DiagnosticCode` enum per phase (parser, checker,
//! codegen).  Bit-blasting is a phase of its own and lives in its own crate, so its
//! two codes are declared here, in [`BlastCode`], and registered in the code
//! registry of VER04i 2.6.1.  The `Display` text of a code is the code itself
//! (`W0812`), exactly as for the other phases, so a log line can be searched for.
//!
//! ## A budget breach names which budget
//!
//! The spec asks for a *detail string*, not just a code: the hostile tests of 13.4
//! must be able to tell "the node budget refused this" from "the depth limit refused
//! this", because a fan-out chain that is meant to exercise one must not be quietly
//! refused by the other.  [`BudgetKind::detail`] is that string, and it is part of
//! the message.
//!
//! ```text
//!   W0813 bit-blast budget exhausted: lowering nodes (limit 1000000) in model `m10`
//!   W0813 bit-blast budget exhausted: lowering depth (limit 64) in model `m64`
//!   W0812 not bit-blastable: model `f`: match is outside the Bool/Bits fragment
//! ```

use std::fmt;

/// The diagnostic codes of the bit-blaster.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BlastCode {
    /// `W0812`: the expression leaves the `Bool` / `Bits` fragment (VER04w 8.4), or the
    /// caller broke a precondition of the lowering or of a provided [`Backend`]
    /// method (a width outside `1..=16`, `to < N`, `hi < lo`, wrong arguments).
    ///
    /// [`Backend`]: crate::Backend
    W0812,
    /// `W0813`: a budget of section 12 ran out before the work it bounds.
    W0813,
}

impl fmt::Display for BlastCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::W0812 => write!(f, "W0812"),
            Self::W0813 => write!(f, "W0813"),
        }
    }
}

/// Which budget a `W0813` is about.  The detail strings are normative (VER04w 8.4 and
/// 13.4 assert two of them).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BudgetKind {
    /// More `Aig::and` calls than `max_ands` (the work of building the circuit).
    AndGates,
    /// More input bits than `max_input_bits`.
    InputBits,
    /// More expression nodes visited than `max_lower_nodes`, inlined bodies included.
    LoweringNodes,
    /// Lowering depth above `max_depth`, counted once across call boundaries.
    LoweringDepth,
    /// A limit above its ceiling (VER04w 12): refused, never silently clamped.
    LimitAboveCeiling,
}

impl BudgetKind {
    /// The detail string of the diagnostic.
    pub fn detail(self) -> &'static str {
        match self {
            Self::AndGates => "AND gates",
            Self::InputBits => "input bits",
            Self::LoweringNodes => "lowering nodes",
            Self::LoweringDepth => "lowering depth",
            Self::LimitAboveCeiling => "limit above its ceiling",
        }
    }
}

/// What went wrong, beyond the code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlastErrorKind {
    /// A construct outside the blastable fragment; the string names it (`match`,
    /// `to_nat`, `multiplication`, a parameter of type `List<Bool>`, ...).
    NotBlastable(String),
    /// A budget ran out.  `limit` is the value that was exceeded.
    Budget {
        /// Which budget.
        kind: BudgetKind,
        /// The limit in force.
        limit: u64,
    },
    /// The named model does not exist in the checked module (or has no body).
    UnknownModel(String),
    /// The arguments given to `lower` do not match the model's parameters.
    BadArguments(String),
    /// A precondition of a [`Backend`](crate::Backend) method was broken.  The
    /// lowering never causes one for a checked document; a direct caller can.
    Precondition(String),
    /// An expression that the checker would have refused (a hand-built tree, or a
    /// `file` that is not the document `checked` was made from).
    IllTyped(String),
}

/// A bit-blast refusal: a code, what happened, the model it happened in and a span.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlastError {
    /// `W0812` or `W0813`.
    pub code: BlastCode,
    /// The specific refusal.
    pub kind: BlastErrorKind,
    /// The model whose body (or signature) was being lowered; empty when the error
    /// is not tied to one (a provided-method precondition called directly).
    pub model: String,
    /// The source span of the offending node, `(0, 0)` when there is none.
    pub span: (usize, usize),
}

/// The longest caller-controlled text a diagnostic will carry, in characters.
pub(crate) const MAX_ECHO: usize = 160;

/// Echo caller-controlled text (a model name, a construct, a message built around one) in a
/// diagnostic: at most [`MAX_ECHO`] characters, and printable ASCII only, anything else (a
/// control character, a newline, an escape, non-ASCII text) becoming `?`.  A hostile
/// document can name a model with a megabyte identifier or an ANSI escape; the refusal
/// that names it must not carry either to a log or a terminal.  Same rule as `hw-proof`'s
/// `echo`, minus its forbidden-word masking, which is receipt policy this crate has no part in.
///
/// ```text
///   echo("sum_of")        -> "sum_of"
///   echo("a\nb\u{1b}[31m") -> "a?b?[31m"
///   echo(<500 'x'>)       -> 160 'x'
/// ```
pub(crate) fn echo(text: &str) -> String {
    text.chars()
        .take(MAX_ECHO)
        .map(|c| {
            if c.is_ascii_graphic() || c == ' ' {
                c
            } else {
                '?'
            }
        })
        .collect()
}

impl BlastError {
    /// A `W0812` naming `construct` in `model`.
    pub fn not_blastable(model: &str, construct: impl AsRef<str>, span: (usize, usize)) -> Self {
        Self {
            code: BlastCode::W0812,
            kind: BlastErrorKind::NotBlastable(echo(construct.as_ref())),
            model: echo(model),
            span,
        }
    }

    /// A `W0813` for `kind`, with the `limit` that was exceeded.
    pub fn budget(model: &str, kind: BudgetKind, limit: u64, span: (usize, usize)) -> Self {
        Self {
            code: BlastCode::W0813,
            kind: BlastErrorKind::Budget { kind, limit },
            model: echo(model),
            span,
        }
    }

    /// A `W0812` for a broken precondition of a provided backend method.
    pub fn precondition(message: impl AsRef<str>) -> Self {
        Self {
            code: BlastCode::W0812,
            kind: BlastErrorKind::Precondition(echo(message.as_ref())),
            model: String::new(),
            span: (0, 0),
        }
    }

    pub(crate) fn unknown_model(name: &str) -> Self {
        Self {
            code: BlastCode::W0812,
            kind: BlastErrorKind::UnknownModel(echo(name)),
            model: echo(name),
            span: (0, 0),
        }
    }

    pub(crate) fn bad_arguments(model: &str, message: impl AsRef<str>) -> Self {
        Self {
            code: BlastCode::W0812,
            kind: BlastErrorKind::BadArguments(echo(message.as_ref())),
            model: echo(model),
            span: (0, 0),
        }
    }

    pub(crate) fn ill_typed(model: &str, message: impl AsRef<str>, span: (usize, usize)) -> Self {
        Self {
            code: BlastCode::W0812,
            kind: BlastErrorKind::IllTyped(echo(message.as_ref())),
            model: echo(model),
            span,
        }
    }

    /// The detail string of a `W0813` (`"lowering nodes"`, ...), `None` for `W0812`.
    pub fn budget_detail(&self) -> Option<&'static str> {
        match &self.kind {
            BlastErrorKind::Budget { kind, .. } => Some(kind.detail()),
            _ => None,
        }
    }
}

impl fmt::Display for BlastError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let in_model = if self.model.is_empty() {
            String::new()
        } else {
            format!(" in model `{}`", self.model)
        };
        match &self.kind {
            BlastErrorKind::NotBlastable(what) => write!(
                f,
                "{} not bit-blastable: model `{}`: {what} is outside the Bool/Bits fragment",
                self.code, self.model
            ),
            BlastErrorKind::Budget { kind, limit } => write!(
                f,
                "{} bit-blast budget exhausted: {} (limit {limit}){in_model}",
                self.code,
                kind.detail()
            ),
            BlastErrorKind::UnknownModel(name) => write!(
                f,
                "{} not bit-blastable: there is no model `{name}` with a body",
                self.code
            ),
            BlastErrorKind::BadArguments(what) => {
                write!(
                    f,
                    "{} not bit-blastable: bad arguments{in_model}: {what}",
                    self.code
                )
            }
            BlastErrorKind::Precondition(what) => {
                write!(f, "{} backend precondition broken: {what}", self.code)
            }
            BlastErrorKind::IllTyped(what) => {
                write!(
                    f,
                    "{} not bit-blastable: ill-typed expression{in_model}: {what}",
                    self.code
                )
            }
        }
    }
}

impl std::error::Error for BlastError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_display_as_their_names() {
        assert_eq!(BlastCode::W0812.to_string(), "W0812");
        assert_eq!(BlastCode::W0813.to_string(), "W0813");
    }

    #[test]
    fn every_budget_has_its_detail_and_it_reaches_the_message() {
        for (kind, detail) in [
            (BudgetKind::AndGates, "AND gates"),
            (BudgetKind::InputBits, "input bits"),
            (BudgetKind::LoweringNodes, "lowering nodes"),
            (BudgetKind::LoweringDepth, "lowering depth"),
            (BudgetKind::LimitAboveCeiling, "limit above its ceiling"),
        ] {
            assert_eq!(kind.detail(), detail);
            let e = BlastError::budget("m", kind, 7, (1, 2));
            assert_eq!(e.code, BlastCode::W0813);
            assert_eq!(e.budget_detail(), Some(detail));
            let text = e.to_string();
            assert!(text.starts_with("W0813 "), "{text}");
            assert!(text.contains(detail) && text.contains("limit 7") && text.contains("`m`"));
        }
    }

    #[test]
    fn echo_is_bounded_and_sanitised() {
        assert_eq!(echo("sum_of"), "sum_of");
        assert_eq!(echo("a\nb\u{1b}[31m\u{e9}\t"), "a?b?[31m??");
        assert_eq!(echo(&"x".repeat(5000)).len(), MAX_ECHO);
        // the bound counts characters, not bytes: 200 two-byte characters become 160 `?`
        assert_eq!(echo(&"\u{e9}".repeat(200)), "?".repeat(MAX_ECHO));
    }

    #[test]
    fn every_constructor_echoes_what_it_is_given() {
        let hostile = format!("m\n\u{1b}[0m{}", "y".repeat(1000));
        let clean =
            |s: &str| s.len() <= MAX_ECHO && s.chars().all(|c| c.is_ascii_graphic() || c == ' ');
        let errors = [
            BlastError::not_blastable(&hostile, &hostile, (0, 0)),
            BlastError::budget(&hostile, BudgetKind::AndGates, 1, (0, 0)),
            BlastError::precondition(&hostile),
            BlastError::unknown_model(&hostile),
            BlastError::bad_arguments(&hostile, &hostile),
            BlastError::ill_typed(&hostile, &hostile, (0, 0)),
        ];
        for e in &errors {
            assert!(clean(&e.model), "model {:?}", e.model);
            let text = e.to_string();
            assert!(!text.contains('\n') && !text.contains('\u{1b}'), "{text:?}");
            // every echoed field is at most 160 characters, so the message is bounded
            assert!(text.len() < 4 * MAX_ECHO + 200, "{} bytes", text.len());
            match &e.kind {
                BlastErrorKind::NotBlastable(s)
                | BlastErrorKind::UnknownModel(s)
                | BlastErrorKind::BadArguments(s)
                | BlastErrorKind::Precondition(s)
                | BlastErrorKind::IllTyped(s) => assert!(clean(s), "{s:?}"),
                BlastErrorKind::Budget { .. } => {}
            }
        }
    }

    #[test]
    fn each_refusal_is_w0812_and_says_what_it_is() {
        let cases = [
            BlastError::not_blastable("f", "match", (3, 4)),
            BlastError::unknown_model("g"),
            BlastError::bad_arguments("f", "expected 2 arguments"),
            BlastError::precondition("zext to 3 bits from 4"),
            BlastError::ill_typed("f", "mixed widths", (0, 1)),
        ];
        for e in cases {
            assert_eq!(e.code, BlastCode::W0812);
            assert_eq!(e.budget_detail(), None);
            assert!(e.to_string().starts_with("W0812 "), "{e}");
        }
        let e = BlastError::not_blastable("f", "match", (3, 4));
        assert!(e.to_string().contains("`f`") && e.to_string().contains("match"));
        assert_eq!(e.span, (3, 4));
        // A budget error with no model omits the "in model" tail.
        let anon = BlastError::budget("", BudgetKind::AndGates, 5, (0, 0));
        assert!(!anon.to_string().contains("in model"));
    }
}
