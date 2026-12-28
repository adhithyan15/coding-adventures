# safex-rosie

An initial, syntax-only Rosie R0a frontend for the shared SafeX language platform.
It uses `GrammarLexer` and `GrammarParser` with generated canonical grammar
tables. It returns inert syntax descriptions, preserving raw braces, nested
structure, decoded literal data and original UTF-8 byte intervals.

```rust
use safex_rosie::{parse, SourceLimits};
let syntax = parse(r#"{"hello" " world"}"#, &SourceLimits::default()).unwrap();
assert_eq!(syntax.profile, "rosie-v1.4.1-r0a-syntax");
assert_eq!(syntax.root.span, 0..18);
```

The profile accepts a solitary double-quoted literal or an explicit raw brace
group containing one or more literals/raw groups. Literal data must be nonempty
printable ASCII; only escaped double quote and backslash are decoded. Source
trivia is ASCII space, tab, CR and LF. Braces inside quotes are data.

In Rosie, a top-level sequence and a parenthesized group are normally **cooked**:
implicit boundaries are inserted between elements. This package refuses them,
including parentheses nested inside raw braces. It also refuses comments, sets,
PEG alternatives/repetition, names, imports, predicates, bindings and denote
strings. A profile refusal does not mean the source is invalid upstream Rosie.

There is no matcher, Pattern IR, VM code emitter, upstream runner or fallback.
Public AST construction confers no execution authority. Later matching requires
separate official-reference conformance and a checked lowering contract.

## Limits and diagnostics

`SourceLimits` is injected on every call. Hard source/piece ceilings are 1 MiB
and 65,536; defaults are 64 KiB and 16,384. Pieces include trivia and EOF, so this
also conservatively bounds tokens. Exact-range capture limits retained lexical
descriptors to 16 MiB and coordinate work to 8 MiB. Raw nesting is capped before
shared-parser recursion at 32; shared rule depth is independently capped at 128.
Decoded bytes, AST nodes and conversion work have separate caller limits and
hard ceilings. Conversion charges each CST node/token and decoded ASCII byte.

Diagnostics expose static identifiers `SFX-ROS-001` through `-010`, a phase,
category, profile and half-open source byte span. Messages never echo source or
provider messages. Shared-provider allocator exhaustion is not claimed
recoverable, nor is exhaustion during standard token/tree allocations. Bounded
admission is not an allocator or sandbox guarantee.

## Source evidence and development

The upstream pin is Rosie v1.4.1 commit
`24dd25e12e650595bb9d37e2d4d12eb45408487a`. The
[independent companion ledger](fixtures/r0a.json) pins selected upstream source
and canonical grammar hashes, with hand-authored values, structure, spans and
refusals. The upstream prose says RPL 1.2 while its selected grammar is named
RPL 1.3; this source review does not claim an official executable was run.
The companion ledger is separate from the twelve-family migration corpus.

Regenerate using the existing separate grammar-tools development application:

```sh
grammar-tools compile-tokens code/grammars/rosie/rosie.tokens -o code/packages/rust/safex-rosie/src/_tokens.rs
grammar-tools compile-grammar code/grammars/rosie/rosie.grammar -o code/packages/rust/safex-rosie/src/_grammar.rs
cargo test --manifest-path code/packages/rust/Cargo.toml --locked -p safex-rosie
```

Projection tests compare the generated files with `grammar-tools` output and
verify fixture/schema/hash identities. Runtime tests check raw versus cooked
refusals, printable ASCII, Unicode/control/escape refusals, full input, every
limit, and owned faults for decoding, structure, spans, suffix dropping, nesting,
provider descriptors and storage refusal. These faults do not mutate globals,
shared providers or the process allocator. The package has only existing
language-platform runtime dependencies and no new dependency exception.

Qualification scope and executed checks are recorded in `QUALIFICATION.md`.
