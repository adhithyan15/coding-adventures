//! # Warrant grammar artifacts (VER04 P006a)
//!
//! The canonical `.tokens` and `.grammar` files are compiled by the existing
//! grammar-tools emitter into ordinary Rust data. These constructors do no
//! file I/O and accept no untrusted source. Their byte-level regeneration and
//! syntax corpus are checked separately.
//!
//! The additive [`source`] module implements P006b1's bounded source admission
//! and CRLF/original-byte relation. A protected lexer/parser, significant-layout
//! origins and parser quotas remain P006b2/b3; admission does not establish
//! syntax/type/proof checking.
//!
//! ## The Rust lane of the hardware profile
//!
//! A document that says `warrant NAME v1 profile hardware` (VER04w) is read by one
//! lane only.  "The Rust lane" means exactly these entry points of this crate:
//! [`parser::parse_hardware_document`], [`checker::check_hardware`],
//! [`codegen::Evaluator::new_hardware`], plus the `warrant-bitblast` crate that a
//! later slice adds.  Every other public entry that takes a document
//! ([`parser::parse_document`], [`checker::check_warrant`], [`codegen::Evaluator::new`],
//! the L0, evidence and corpus generators) **refuses** a hardware document with
//! `W0809`, so a forgotten or future entry point refuses instead of accepting
//! (VER04w 9.1).  [`parser::refuse_in_lane`] is the one shared check.  The domain
//! resolver ([`domain::DomainEnv`] and what takes it) and `warrant-corpus-gen`'s
//! entries refuse the same way.  The few helpers that cannot return an error
//! (`evidence::type_mentions`, `evidence::tuple1_field_flip_last_eligible`,
//! `corpus::inout_descriptor`) fail closed for a hardware file: "mentions",
//! "not eligible", "no descriptor".  Inside this crate, a direct `match` over
//! `TypeExpr`, `Type` or `EvalValue` has no wildcard arm; a tuple-scrutinee
//! match, `if let` or `matches!` can still default for a future variant, which
//! is why slices 3 and 4 must visit each one (VER04w 14).

#[rustfmt::skip]
mod _parser;
#[rustfmt::skip]
mod _tokens;

pub mod binding;
pub mod bits;
pub mod checker;
pub mod codegen;
pub mod corpus;
pub mod domain;
pub mod driver;
pub mod evidence;
pub mod fixed;
pub mod layout;
pub mod parser;
pub mod patterns;
pub mod source;
pub mod vectors;

pub use _parser::parser_grammar;
pub use _tokens::token_grammar;
