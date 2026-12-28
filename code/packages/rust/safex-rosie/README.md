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

## Opt-in R0d fixed-width raw choices

The separate development entry points `parse_choices`, `translate_choices` and
`compile_choices` admit explicit raw alternatives while the existing R0c APIs
keep refusing choices. The choice table pair is separately generated by the
same shared language tools; the original R0c grammar/projections stay unchanged.
The library has no handwritten alternative source parser.

```rust
use safex_rosie::{compile_choices, ChoiceOptions};
let pattern = compile_choices(r#"{{"a" / [bc]} "!"}"#, &ChoiceOptions::default()).unwrap();
assert_eq!(pattern.find("b!suffix"), Ok(Some(0..2)));
```

Each choice arm is one literal, class or raw group; group a multi-item arm with
its own braces. Rosie adjacency and `/` have equal precedence and associate
right. The mixed form `{"a" "b" / "c" "d"}` is refused rather than assigned
regex precedence. Every admitted choice must recursively have one identical,
positive ASCII byte width. Overlapping or duplicate arms are permitted: all
successful arms end at the same offset, so a capture-free continuation cannot
distinguish PEG commitment from retry. The variable-width counterexample
`{{"a" / "ab"} "c"}` is refused before IR construction. No cooked boundary,
capture, predicate, repetition, name, import or new literal/class spelling is
admitted.

`ChoiceOptions` contains existing `base: Options` and independent `choices:
ChoiceLimits`. Default scope remains AtStart. The hard/default choice limits
are 16 arms per choice, 256 total arm edges and 64 choice nodes. A flat typed
token guard admits these budgets before shared-parser recursion; it cannot
accept syntax. Conversion independently charges branches before owned vector
storage. All existing source/AST/class/parser/work limits remain active.
The allocation-free eligibility walk independently proves widths and branch
budgets before final IR sizing/emission. It retains one ordered VM `Choice`
node and original arm/brace ranges, without Cartesian expansion.

For N nonempty AST nodes, L decoded literal bytes and C class items, R0d
lowering costs `6N-3+L+3C` logical work units: one eligibility walk plus the
existing sizing/emission walks. The final IR node cap does not bound earlier
syntax buffers; they retain their own stage caps. `ChoiceCompileError` exposes
the typed `cause()`, source span and code while `profile()` identifies
`rosie-v1.4.1-r0d-fixed-width-choice-cpu`, including checked-core refusals.
`SFX-ROS-016` identifies choice admission, `-017` width/data eligibility, and
`-018` width overflow. Refusals are never successful no-match results.

The new companion syntax ledger is independent of the frozen native matching
projection. The latter contains all 21 authored Rosie sources and 9,546
scope/text cells, observed before this implementation with 7,341 native prefix
queries and independently audited raw frames. Tests compare every cell with an
independent PEG model and separately assembled checked IR. These are finite
Boolean/selected-span tests; neither capture trees, general language coverage,
performance nor SIMD execution is claimed. Current-main functional restack
checks are summarized in [the R0d qualification record](evidence/r0d-restack/README.md).
Independent release gating remains separate.
