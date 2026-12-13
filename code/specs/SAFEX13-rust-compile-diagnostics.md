# SAFEX13: Rust checked-compile diagnostics

## Status and scope

This contract extends the first Rust checked-compiler step in
[`SAFEX00-checked-pattern-language.md`](SAFEX00-checked-pattern-language.md).
It defines stable diagnostics for checked compilation only. It does not qualify
matching, establish all-input language conformance, or change the legacy
`Regex` parser's compatibility behavior.

Checked compilation also validates its emitted private VM program before
constructing `CheckedPattern`, as specified by
[`SAFEX18`](SAFEX18-rust-emitted-program-validation.md). That validator may
return the additional internal category below; it does not reinterpret valid
source as malformed.

## Public result shape

`CompileError` keeps its typed category (`InvalidPattern`, `Unsupported`,
`ResourceLimitExceeded`, or `CompilerInvariant`) and carries a stable
`DiagnosticId` plus an optional `SourceSpan`. A span is a half-open UTF-8 byte
interval into the exact source passed to `CheckedPattern::compile`. Syntax and unsupported-construct errors
must carry a span. A resource error caused only by a global configured ceiling
may carry no span; a source-local resource error should carry the triggering
source span when that location is known without additional scanning.

The compiler must assign metadata at the detection site. It must not recover a
position or category by parsing `Display` text, feature labels, or another
human-readable message. Diagnostics contain a short explanation and do not
include source contents by default. `InvalidPattern`, `Unsupported`, and
`ResourceLimitExceeded` remain distinct and are never converted into no-match.
The checked AST parser is the syntax authority and returns typed internal
failure data containing category, stable ID, and character-index span. The
checked decoder records UTF-8 byte offsets while building its bounded scalar
buffer, then translates the parser span without rescanning source after a
failure. The compatibility parser keeps its existing error/API behavior.

No diagnostic construction may add an unmetered source scan or unbounded
allocation. Any span-offset table or diagnostic-owned data must fit the
existing checked source/work/storage accounting; static diagnostic IDs and
bounded messages are preferred. For the checked parser's scalar buffer of
`S` Unicode scalar values, the UTF-8 offset table reserves `S + 1` `usize`
slots, including the terminal `source.len()` sentinel. The compile storage
envelope charges `S * size_of::<char>() + (S + 1) * size_of::<usize>()` before
either vector is allocated, and preprocessing work is precharged from the
source byte ceiling before counting scalars.

## ID mapping

The stable mapping follows the closed catalog in SAFEX00:

| Diagnostic ID | Cause / category |
|---|---|
| `SFX-REJ-001` | Backreference syntax; `Unsupported` |
| `SFX-REJ-002` | Lookaround syntax; `Unsupported` |
| `SFX-REJ-003` | Recursive/subroutine, conditional, embedded-code, atomic, or possessive syntax; `Unsupported` |
| `SFX-REJ-004` | Unknown escape, shorthand/property class, word boundary, inline flag, or other excluded construct; `Unsupported` |
| `SFX-REJ-005` | Malformed or descending class range, malformed brace form, or invalid bound; `InvalidPattern` |
| `SFX-SRC-001` | Other malformed source structure, such as unmatched group delimiter; `InvalidPattern` |
| `SFX-LIM-001` | Source byte ceiling; `ResourceLimitExceeded` |
| `SFX-LIM-002` | Parse steps, AST nodes, or nesting ceiling; `ResourceLimitExceeded` |
| `SFX-LIM-003` | Mandatory minimum or finite maximum repetition ceiling; `ResourceLimitExceeded` |
| `SFX-LIM-004` | Compile steps, instruction count, program storage ceiling, or refusal of checked limit configurations above implementation hard caps; `ResourceLimitExceeded` |
| `SFX-INT-001` | Emitted checked program violates a private structural invariant; `CompilerInvariant` |

The IDs for accepted constructs in SAFEX00 identify language constructs, not
errors. A successful compile has no diagnostic ID. Checked compilation uses
the rejection/resource IDs above and the emitted-program internal ID
`SFX-INT-001`; runtime IDs (`SFX-LIM-005` and `SFX-LIM-006`) belong to the
separately metered execution API.
An unsupported checked limit configuration is rejected before source
inspection, maps to `SFX-LIM-004`, and has no source span because no source
token caused the refusal.

`CompilerInvariant` has no source span and owns no allocated message text.
Its display uses fixed text. It is distinct from `InvalidPattern`,
`Unsupported`, and `ResourceLimitExceeded`, and callers must not convert it to
`NoMatch` or retry a legacy engine. Adding this enum variant requires downstream
exhaustive matches to handle the new category. The public error need not expose
which individual private check failed.

Within rejected forms, an ASCII digit escape is `SFX-REJ-001`; lookaround
prefixes are `SFX-REJ-002`; recursion, subroutine, conditional, embedded-code,
atomic, and possessive forms are `SFX-REJ-003`; unsupported escapes/classes,
flags, and lazy suffixes are `SFX-REJ-004`. The parser reports the first
grammar failure reached left to right. Resource preflight may fail before
parsing and therefore may precede source diagnostics.

## Span rules

Spans are UTF-8 byte offsets, never scalar indexes. For a token-triggered
error, the span covers the offending token (for example, the full escape or
unsupported group prefix). For an unclosed group or class, it covers the
opening delimiter. For a descending range, it covers the range expression,
including both endpoints and `-`. For a malformed repetition, it covers the
brace expression from `{` through the last source byte consumed by that
construct, or the opening `{` when parsing cannot safely identify a wider
construct. A source-wide error discovered only after the configured limit is
exceeded may use the triggering prefix `[0, max_source_bytes)` or no span if no
precise trigger is available. Spans must be ordered, within source bounds, and
on UTF-8 boundaries.

Required pinned examples (source strings are exact):

| Source / limit | Error ID | Span |
|---|---|---|
| `)(?=a` | `SFX-SRC-001` | `0..1` |
| `(?=a)` | `SFX-REJ-002` | `0..3` |
| `\q` | `SFX-REJ-004` | `0..2` |
| `é\q` | `SFX-REJ-004` | `2..4` UTF-8 bytes |
| `a{}` | `SFX-REJ-005` | `1..3` |
| `[z-a]` | `SFX-REJ-005` | `1..4` |
| `(a` | `SFX-SRC-001` | `0..1` |
| `(a)(b)` with `max_capture_groups = 1` | `SFX-LIM-002` | `3..4` |
| `é(a)(b)` with `max_capture_groups = 1` | `SFX-LIM-002` | `5..6` UTF-8 bytes |
| `a{3}` with `max_repeat = 2` | `SFX-LIM-003` | `1..4` |
| `abc` with `max_parse_steps = 0` | `SFX-LIM-002` | no span (global ceiling) |

The existing `start`/`end` byte fields agree with `SourceSpan` when present.
Global resource errors may expose no span; source-derived errors with a
triggering token carry that token's span.

## Required tests and evidence boundary

Tests pin IDs and byte spans for representative valid input (successful
construction), unsupported and malformed forms, overflow, class/range and
repetition locations, and a multibyte scalar before an error. They also prove
that configured work exhaustion remains a resource error with its LIM ID and
is not recast as syntax. The capture-group source preflight retains the byte
offset of the first excess capturing `(` during its existing bounded scan;
noncapturing groups, escaped parentheses, and parentheses inside classes do
not count. Exact-limit groups remain accepted and the first group above the
limit reports its opening delimiter. These are source-level diagnostic checks;
they are not exhaustive language or all-input proof.
