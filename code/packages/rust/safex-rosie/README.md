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

The R0a parse API exposes no matcher or executable artifact. Public AST
construction confers no execution authority. The separate experimental R0b
CPU bridge described below always uses the checked VM constructor and has no
upstream runner or fallback.

## Experimental R0b CPU bridge

`translate(source, &Options)` lowers unchanged admitted source to public candidate
Pattern IR: literal values stay exact-case, each raw group keeps its sequence
node, and every node retains its quote/brace source interval. `compile` always
passes this description through `CheckedPattern::compile`; an arbitrary public
IR value is not a certificate. Only Boolean and selected byte-span queries are
offered as R0b operations.

```rust
use safex_rosie::{compile, Options, Scope};
let compiled = compile(r#"{"a" {"b"}}"#, &Options {
    scope: Scope::Search, ..Options::default()
}).unwrap();
assert_eq!(compiled.find("🙂ab!"), Ok(Some(4..6)));
```

Scope defaults to `AtStart`, matching Rosie's prefix entry. `WholeText` and
`Search` are explicit host operation constraints, applied before execution.
Unlike pattern data, input text can contain arbitrary valid UTF-8 and NUL.
There is no case folding, normalization or PEG feature widening.

`Options` supplies source limits, VM limits and independent translation limits.
IR nodes default to 4,096 (65,536 hard); lowering work defaults to 16,384
(262,144 hard). A sizing walk admits node/edge work and node count, then admits
the full emission walk before IR storage is reserved. An N-node nonempty tree
uses `4N-2` work units; literal values move without another decoding/copy pass.
Storage and core compilation failures stay typed errors, never no-match.
New frontend identifiers are `SFX-ROS-011` (IR nodes), `-012` (lowering work)
and `-013` (IR storage/structure). Readonly generic core access grants no extra
Rosie operation or compatibility claim.

R0b is an experimental, narrowly scoped development profile. Independent literal
models, separately constructed checked VM patterns and offline observations
from a locally source-built pinned Rosie library are distinct evidence stages.
They do not establish official prebuilt-binary behavior, general Rosie
compatibility, population coverage or performance results. The retained native
reference covers 111 unchanged sources and 5,370 finite scope/text cells;
AtStart is native prefix matching, while Search and WholeText use explicit host
adapters valid only for these nonempty fixed-literal expressions. See
`CPU-LITERAL-QUALIFICATION.md` and `evidence/r0b-reference/README.md`.
The source grammar and R0a ledger are unchanged; no cross-frontend snippet path
or foreign source compiler is registered by this slice.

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
