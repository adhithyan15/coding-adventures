# safex-rosie

A bounded Rosie v1.4.1 R0c frontend for the shared SafeX language platform. It
recognizes raw literal/class sequences through `GrammarLexer` and `GrammarParser`
using generated canonical grammar tables, then translates the inert syntax into
public Pattern IR. `compile` always calls `CheckedPattern::compile`; public AST
or IR construction alone confers no execution authority.

```rust
use safex_rosie::{compile, Options, Scope};
let pattern = compile(r#"{"id" [0-9] [a-z]}"#, &Options {
    scope: Scope::Search, ..Options::default()
}).unwrap();
assert_eq!(pattern.find("🙂id7a!"), Ok(Some(4..8)));
```

The admitted source is a solitary literal, class, or explicit raw brace group
containing one or more literal/class/raw-group items. Literals contain nonempty
printable ASCII with only escaped quote/backslash decoded. Class lists such as
`[cba_]` contain distinct unescaped ASCII alphanumeric/underscore members; ranges
such as `[A-z]` have two strictly ascending endpoints from that same alphabet.
Ranges include all intermediate ASCII values, including the punctuation between
`Z` and `a`. Each class consumes one ASCII byte/scalar. Original bracket, quote
and brace byte spans and nested raw-group structure remain inspectable.

Empty/duplicate lists, equal/reversed endpoints, range fragments, class escapes,
class punctuation/whitespace, complemented/named classes and Unicode endpoints
receive profile refusals. Rosie has a broader class language; this package does
not declare other forms invalid upstream. Top-level multi-item sequences and
parentheses are **cooked** in Rosie and insert implicit boundaries. This profile
refuses them, including parentheses inside raw braces. Comments, PEG choices and
repetition, names, imports, predicates, bindings and denote strings are refused.
No foreign compiler, cross-frontend snippet, upstream runner or fallback exists.

`parse(source, &SourceLimits)` returns inert syntax under profile
`rosie-v1.4.1-r0c-syntax`. `translate(source, &Options)` returns inert candidate
IR under `rosie-v1.4.1-r0c-ascii-class-cpu`; lists become sorted/coalesced canonical
VM `Set` ranges rather than enumerated alternatives. Raw groups remain sequence
nodes, including one-child groups. The `CompiledPattern` exposes Boolean and
selected half-open UTF-8 byte-span queries plus readonly inspection.

Scope defaults to `AtStart`, matching Rosie's native prefix entry. `WholeText`
and `Search` are explicit operation constraints applied before execution. Text
may contain any valid UTF-8, including NUL; class membership remains ASCII.
No case folding, normalization, capture or general PEG qualification is implied.

`SourceLimits` independently bounds source bytes (64 KiB default, 1 MiB hard),
emitted pieces including trivia/EOF (16,384/65,536), retained descriptors (16 MiB),
coordinate work (8 MiB), raw nesting before recursion (32), shared rule depth
(128), literal bytes, AST nodes and conversion work. Source trivia is only ASCII
space/tab/CR/LF. `max_class_items` bounds aggregate list members plus range
endpoints across every group (4,096 default, 65,536 hard), checked before class
member storage. Conversion charges each CST node/token and literal/class byte.

`Options` also injects VM limits, IR node count (4,096/65,536) and lowering work
(16,384/262,144). For N nodes and C class items, the two walks cost
`4N-2+2C` logical units; all emission work is admitted before candidate node,
child-link or class-range allocation. Literal values move without another decode
pass; ranges do not expand to nodes or one entry per matching codepoint. Errors
remain typed refusals, never negative matches. `SFX-ROS-014` identifies class
profile data refusal; `-015` identifies aggregate class-item exhaustion. Other
static diagnostics retain source ranges, phase/category and profile identity.
Host allocator exhaustion inside shared providers remains outside this guarantee.

The R0a/R0b fixtures and reports are immutable historical finite observations,
rerun for the unchanged literal subset. `fixtures/r0c.json` separately binds the
current canonical grammar, pinned source evidence and independent class syntax
facts; it does not change the twelve-family migration corpus. Independent
class-membership models, checked VM comparisons and separately retained native
reference observations are distinct evidence. See `CPU-CLASS-QUALIFICATION.md`.
No general Rosie compatibility, population coverage, SIMD or performance result
is claimed. Capability analysis of dependency boundaries remains its G-1 gap;
empty direct capability declarations alone are not a sandbox proof.

Run `bash -e BUILD` for package capability analysis, native tests and doctests.
`BUILD_windows` retains the equivalent Windows package commands. Grammar tests
check exact generated projections; no generation or upstream process runs in the
shipping library.
