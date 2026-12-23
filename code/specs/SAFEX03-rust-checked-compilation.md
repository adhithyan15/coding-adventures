# SAFEX03: Rust checked compilation boundary

## Scope

This specification defines the initial Rust compile-only step toward the
first executable SafeX profile in [SAFEX00](SAFEX00-checked-pattern-language.md).
It does not qualify matching or claim that the existing `Regex` API is SafeX.
The checked API is a separate profile; legacy callers retain their existing
compatibility behavior until migrated explicitly.

## Public contract

The `regex_engine::checked` module exposes `CompileLimits`, `CompileError`,
`CompileResource`, and `CheckedPattern::compile(source, limits)`. Checked v0 is
case-sensitive and has no inline flags or Unicode shorthand options. A successful
`CheckedPattern` owns a compiled program behind private fields. Callers cannot
construct it from an AST, a legacy `Regex`, serialized program data, or raw
instructions. This first commit exposes no matching, iteration, capture,
replacement, or conversion methods; each operation requires its own SafeX
accounting before it becomes public.

`CompileError` distinguishes `InvalidPattern`, `Unsupported`, and
`ResourceLimitExceeded`. Each error carries a stable `DiagnosticId`; source-local
failures carry an optional half-open UTF-8 byte `SourceSpan`, while global
configuration ceilings may have no span. `diagnostic_id()` and `source_span()`
provide stable accessors without inspecting display text. The closed ID mapping,
span rules, and pinned source examples are defined by
[SAFEX13](SAFEX13-rust-compile-diagnostics.md). A failed compile is never
represented by a successful pattern or by `NoMatch`.

## Compile limits

Limits are separately configurable and finite. Defaults are published with the
implementation. The initial compile limits include:

The current AST/parser supports repetition bounds through 100,000, group
nesting through 250, and the VM representation supports at most 1,000 capture
groups. Checked callers may set lower ceilings; a `CompileLimits` configuration
above any implementation maximum is rejected up front as
`ResourceLimitExceeded(UnsupportedConfiguration)`. This is a configuration
error, not a source syntax error. The checked parser independently enforces the
250 nesting stop even if a future caller bypasses checked configuration
validation. This is group nesting, as named by `CompileLimits`; a repetition
wrapper does not consume another group-depth unit. The parser is the only
checked AST constructor. With at most 250 groups and at most one repeat,
alternation, and concatenation node on a path per group (plus the root wrappers
and leaf), any checked AST path is bounded by `4 * 250 + 3` nodes. Recursive
compiler walks therefore have a finite structural ceiling independent of the
caller-selected lower group limit.

- maximum UTF-8 source bytes, checked before Unicode decoding or source-sized
  temporary allocation;
- parser steps and AST nodes, charged before parsing work and before adding
  nodes to owned collections. Preflight charges a conservative 16 scalar
  inspections per source scalar; explicit class normalization uses insertion
  sort and merge, charging every comparison and move before it occurs. Since
  all ranges originate in the bounded source, total normalization work is
  prebounded by three times the square of its scalar length;
- maximum nesting depth;
- maximum capture groups retained in the current VM representation;
- maximum quantifier bound, including the minimum in `{m,}`;
- maximum emitted instructions and compiler steps, charged before emission or
  traversal work. One compiler step unit is an AST visit, an expanded repeat
  copy, an emitted instruction, an emitted-program validation instruction
  inspection, or a class-range entry inspection. SAFEX18's range-summary pass
  visits every checked AST node once and includes that exact count `A` in the
  compiler-work admission, including children of a zero-copy repetition whose
  emitted class-range count is zero. It charges one unit before each node visit
  using only the remaining compile-step allowance after known emitter and
  instruction/header work. The checked compiler calculates and admits a
  conservative expansion-aware ceiling before invoking the emitter. It also
  computes the exact instruction count `I`, emitted class-range count `R`, and
  range-summary visit count `A` before the emitter grows its vector;
- maximum conservative compiled-program bytes, including instructions,
  class ranges duplicated by repetition expansion, and capture metadata. The
  compiler checks this weighted bound before cloning class ranges into bytecode.
  Any uncertainty in accounting uses a conservative estimate; allocator
  bookkeeping is outside the logical byte count.

All counter arithmetic is checked. A counter overflow returns
`ResourceLimitExceeded` for the associated resource. Quantifier integer
overflow is an invalid or unsupported pattern diagnostic, never a literal
fallback. A configured limit is checked before the corresponding allocation or
work unit, not after building an over-limit value.

Before `CheckedPattern` construction, the emitted private VM program is checked
for bounded structural invariants under
[SAFEX18](SAFEX18-rust-emitted-program-validation.md). The compiler charges its
known work floor before range derivation, bounds each `A` visit against the
remaining allowance, then admits `A + I + R + 1` plus emitter work before
emission. A
malformed compiler product returns the distinct allocation-free
`CompilerInvariant` diagnostic `SFX-INT-001`; it is neither source syntax nor
a resource exhaustion.

## Checked syntax

The checked parser accepts only constructs admitted by SAFEX00's initial Rust
boolean profile. Unknown escapes, unknown properties or flags, backreferences,
and other excluded constructs are `Unsupported`; malformed accepted constructs
are `InvalidPattern`. The existing engine's permissive escape-as-literal
behavior is not inherited by the checked profile. Legacy `Regex::new` and
`RegexBuilder` remain unchanged by this boundary. (Separately, regex-engine
0.7.0, issue #22557, made the legacy parser refuse unknown escapes too; it
still takes escaped ASCII punctuation literally. regex-engine 0.8.0 adds
`\A`, `\z` and the `\x`, `\u`, `\U` code-point escapes to the legacy parser
only; the checked profile still returns `Unsupported` for all of them.
regex-engine 0.9.0, issue #22595, adds multi-line `^`/`$` under `(?m)` and
scoped flag groups to the legacy parser only; the checked profile still returns
`Unsupported` for every flag group, and its `^`/`$` still mean the start and end
of the text. 0.9.0 also bounds legacy compile memory, issue #22626; the checked
limits on this page are unchanged.)

## Evidence and limits

Tests must cover exact and one-over source, parser-step, node, group, repetition,
instruction,
compiler-step, and program-byte limits; numeric overflow; unsupported escapes
and backreferences; and invalid syntax. Boundary tests are deterministic and
assert the typed resource or syntax category. The compile-only API makes no
claim about runtime input, match-work, live-thread, iteration, capture, or
output budgets. Those remain unqualified until a separately metered runtime
API is added under `CheckedPattern`.
