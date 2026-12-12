# SAFEX03: Rust checked compilation boundary

## Scope

This specification defines the initial Rust compile-only step toward the
first executable SafeX profile in [SAFEX00](SAFEX00-checked-pattern-language.md).
It does not qualify matching or claim that the existing `Regex` API is SafeX.
The checked API is a separate profile; legacy callers retain their existing
compatibility behavior until migrated explicitly.

## Public contract

The `regex_engine::checked` module exposes `CompileLimits`, `CompileOptions`,
`CompileError`, `CompileResource`, and `CheckedPattern::compile(source, limits)`.
`compile_with_options(source, limits, options)` supplies explicit case folding.
A successful
`CheckedPattern` owns a compiled program behind private fields. Callers cannot
construct it from an AST, a legacy `Regex`, serialized program data, or raw
instructions. This first commit exposes no matching, iteration, capture,
replacement, or conversion methods; each operation requires its own SafeX
accounting before it becomes public.

`CompileError` distinguishes `InvalidPattern` (including source span),
`Unsupported` (including source span and feature), and
`ResourceLimitExceeded` (including the named exhausted resource). A failed
compile is never represented by a successful pattern or by `NoMatch`.

## Compile limits

Limits are separately configurable and finite. Defaults are published with the
implementation. The initial compile limits include:

- maximum UTF-8 source bytes, checked before Unicode decoding or source-sized
  temporary allocation;
- parser steps and AST nodes, charged before parsing work and before adding
  nodes/edges to owned collections;
- maximum nesting depth;
- maximum capture groups retained in the current VM representation;
- maximum emitted instructions and compiler steps, charged before emission or
  traversal work;
- maximum conservative compiled-program bytes, including instructions,
  class predicates/ranges, and capture metadata. Any uncertainty in accounting
  uses a conservative estimate; the implementation must state that allocator
  bookkeeping is outside the logical byte count.

All counter arithmetic is checked. A counter overflow returns
`ResourceLimitExceeded` for the associated resource. Quantifier integer
overflow is an invalid or unsupported pattern diagnostic, never a literal
fallback. A configured limit is checked before the corresponding allocation or
work unit, not after building an over-limit value.

## Checked syntax

The checked parser accepts only constructs admitted by SAFEX00's initial Rust
boolean profile. Unknown escapes, unknown properties or flags, backreferences,
and other excluded constructs are `Unsupported`; malformed accepted constructs
are `InvalidPattern`. The existing engine's permissive escape-as-literal
behavior is not inherited by the checked profile. Legacy `Regex::new` and
`RegexBuilder` remain unchanged by this boundary.

## Evidence and limits

Tests must cover exact and one-over source, parser-step, node, group, instruction,
compiler-step, and program-byte limits; numeric overflow; unsupported escapes
and backreferences; and invalid syntax. Boundary tests are deterministic and
assert the typed resource or syntax category. The compile-only API makes no
claim about runtime input, match-work, live-thread, iteration, capture, or
output budgets. Those remain unqualified until a separately metered runtime
API is added under `CheckedPattern`.
