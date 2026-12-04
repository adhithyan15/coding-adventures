/// Lex states — the bookkeeping the lexer needs to disambiguate
/// Ruby's context-sensitive constructs.
library;

/// Ruby lex state, mirroring MRI's `parse.y` enum (simplified).
enum LexState {
  /// Beginning of expression — the initial state. `/` is a regex literal.
  exprBeg,

  /// Mid-expression, immediately after a binary operator. `/` is a regex.
  exprMid,

  /// After a value-yielding token. `/` is binary division.
  exprEnd,

  /// After a method-shaped name. The oracle adjudicates `/`.
  exprArg,

  /// After `def`, `class`, or `module`.
  exprFname,

  /// After `.` or `::`.
  exprDot;

  /// The initial state.
  static const LexState initial = LexState.exprBeg;

  /// `true` iff `/` here is a regex literal. Callers must handle
  /// [LexState.exprArg] separately by consulting the oracle.
  bool get slashIsRegex => this == LexState.exprBeg || this == LexState.exprMid;

  /// `true` iff `/` here is unambiguously binary division.
  bool get slashIsDivision => this == LexState.exprEnd;

  /// `true` iff this is an ambiguous position ([LexState.exprArg])
  /// where the oracle must adjudicate.
  bool get needsOracleForSlash => this == LexState.exprArg;
}
