//! The documented implementation limits (NIB00 section N16, `nib.E27-limit`).
//!
//! N16 lets an implementation refuse a program that exceeds a limit of its own,
//! provided it (a) never goes below the *guaranteed minimums* of N16, (b) only
//! limits the quantities N16 lists, and (c) refuses with `E27` rather than
//! panicking, overflowing its stack or exhausting memory.
//!
//! Every limit here is at or above the guaranteed minimum.  Nesting is the one
//! that protects the stack: the parser counts it with an explicit counter and
//! refuses at the limit, so no input can recurse deeper than `MAX_NESTING`
//! (times the handful of precedence levels) however long it is.  Long
//! left-associative operator chains do not recurse at all: the parser builds
//! them with a loop, and the checker and interpreter walk them with loops.

/// Source size in bytes.  Guaranteed minimum: 1 MiB.
pub const MAX_SOURCE_BYTES: usize = 2 * 1024 * 1024;

/// Syntactic nesting depth: enclosing blocks, parentheses, prefix operators
/// and call argument lists, counted together.  Guaranteed minimum: 64.
pub const MAX_NESTING: usize = 100;

/// Binary operators in one expression.  Guaranteed minimum: 1024.
pub const MAX_OPERATORS_PER_EXPR: usize = 100_000;

/// Functions in a program.  Guaranteed minimum: 256.
pub const MAX_FUNCTIONS: usize = 4096;

/// Statics, and separately consts.  Guaranteed minimum: 256.
pub const MAX_GLOBALS_PER_KIND: usize = 4096;

/// Locals in one function (parameters, `let`s and `for` variables together).
/// Guaranteed minimum: 64.
pub const MAX_LOCALS: usize = 1024;

/// Statements in one block.  Guaranteed minimum: 1024.
pub const MAX_STATEMENTS_PER_BLOCK: usize = 65_536;

/// Identifier length in characters.  Guaranteed minimum: 64.
pub const MAX_IDENTIFIER_LEN: usize = 256;
