# safex-lang

The source front end of **SafeX**, a readable pattern language
(`code/specs/SAFEX20-safex-pattern-language.md`).

SafeX patterns are written in words, say where they apply, and are refused at
compile time when the same text can be read two ways. Matching is done by
`safex-vm`, which does not backtrack.

## Where it sits

```text
safex-lang          this crate: source -> checked pattern, explain
  |-- parser        shared grammar-driven parser
  |-- lexer         shared grammar-driven lexer
  |-- grammar-tools the grammar file format
  `-- safex-vm      pattern IR, validators, ambiguity check, matching
```

Nothing below depends on this crate (`tests/layering.rs`). It does no host
I/O and needs no capabilities: modules come from a loader the caller injects.
SafeX itself touches no file system. A host passes module bytes through
`MemoryLoader` (from embedded sources, for example) or its own
`ModuleLoader`; reading them from files is the host's job.

## Use

```rust
use safex_lang::{compile, explain, Options, Parameters};

let source = "\
pattern pair:
    anywhere in the text
    capture key: letters
    \"=\"
    capture value: between 1 and 5 of digit
";
let options = Options::default();
let pattern = compile(source, None, &Parameters::new(), &options).unwrap();
assert_eq!(pattern.find_all("a=1, bb=22").unwrap().len(), 2);
assert_eq!(
    pattern.replace("a=1", "{value}:{key}").unwrap(),
    "1:a"
);
let words = explain(source, &Parameters::new(), &options).unwrap();
assert!(words.contains("captures: key"));
```

`cargo run -p safex-lang --example safex -- "$(cat p.safex)" 'some input'`
explains a pattern and runs it once.

Outside text enters a pattern only through a `parameter`, and is always
matched literally.

## `trimmed` captures

`capture value: X, trimmed` returns the value without its leading and trailing
ASCII whitespace; what matches does not change. The ambiguity check still
compares the raw spans, so `spaces, capture value: rest of line, trimmed` is
refused. Require the value to start at a character that is not a space:

```text
spaces
optional capture value: (any character except a line break except " ", rest of line), trimmed
```

Exclude `" "`, not `whitespace`: `spaces` takes U+0020 only, so a value that
began with a tab would make the line fail to match. With this form, spaces and
nothing else leave the value absent, while a tab and nothing else give the
empty text. A trimmed capture cannot be compared (`SFX-PRIM-007`).

## Balanced brackets: `nested`

The job regexes do with recursion, `(?R)`, bounded to a depth you state:

```rust
use safex_lang::{compile, Options, Parameters};

let balanced = "\
pattern balanced:
    whole text
    nested \"(\" and \")\", at most 3 deep, containing ascii letter or \",\"
";
let p = compile(balanced, None, &Parameters::new(), &Options::default()).unwrap();
assert!(p.is_match("(a,(b,(c)))").unwrap());
assert!(!p.is_match("((((a))))").unwrap()); // four deep
assert!(!p.is_match("(a,(b)").unwrap()); // not closed
```

- OPEN and CLOSE are one character each and differ (`SFX-PRIM-004`).
- The content is one character or one character set, any number of times. A
  delimiter is never content, even if the set holds it.
- Longer delimiters (`/*`, `*/`) and other content are `SFX-NYI-001`.
- The depth is at least 1 (`SFX-BOUND-001`) and at most 64 by default
  (`SFX-LIM-003`).
- A list whose item or separator holds `nested` is refused (`SFX-LIM-007`).

## Separated lists split one way

`X, repeated, separated by S` is refused (`SFX-AMBIG-004`) when a text that
matches `S` can reach into an item, or when one text has two readings, even if
no captured value changes (SAFEX20 §7.5). A consumer that cuts at `S` would
otherwise be handed an item the pattern never saw:

```rust
use safex_lang::{compile, Code, Options, Parameters};

let dates = "pattern p:\n    whole text\n    \
    (exactly 4 of digit, \"-\", exactly 2 of digit), repeated, separated by \"-\"\n";
let refused = compile(dates, None, &Parameters::new(), &Options::default()).unwrap_err();
assert_eq!(refused.codes(), [Code::AmbiguousSeparator]);
```

There is no switch that turns this into a warning.

A run that only fills is not a separator: in a DNS label, `alnum, optional
(between 0 and 61 of (alnum or "-"), alnum)`, the middle may be nothing and
may be more of what stands at the ends, so nothing is parted there.

A list is first searched with every look-around and position test ignored,
which can only find more splits; only if that finds one is it searched as
written. `tests/standard_modules.rs` holds a copy of `safex-std`'s modules and
checks that each built-in, and a list of each at every safe separator,
compiles with the default budgets.

The list written out, `X, any number of (S, X)` or `any number of (X, S), X`,
is judged the same way, also with a terminator, a leading separator or further
copies written beside it. Because `S, X` does not say where `S` ends, every
possible split of the repeated body may be judged, so a written-out list can be
refused although the list you meant splits one way. Measured on small random
lists: about 1 in 1,000 or less for the list alone, 24% to 30% with a
terminator or a leading separator, 4% to 5% with other literal text before it,
and about 40% where that text looks like the end of the separator (SAFEX20
§7.5). `separated by` avoids it. That
recognition also has limits. These are **not** read as
that list, and can split two ways with no error:

- copies of the item that match the same text but are written with different
  steps (`digit, any number of digit` written for `digits` on one side,
  or `"ab"` beside `"a", "b"`),
  or anything, even a look-around, between the item and the repetition;
- a choice as the repeated body, or between the item and the repetition;
- two or more rounds in one body (`X, any number of (S, X, S, X)`), or a
  separator that is only copies of the item (`X, any number of (X, X)`);
- a repetition of the rounds repeated again with a minimum above one;
- a fixed number of copies with no repetition (`X, S, X`);
- a terminated list with no item beside it (`any number of (X, ";")`), and
  the path form with a leading separator (`any number of ("/", segment)`),
  which compiles with at most `SFX-AMBIG-003-W` when a segment may hold `/`;
  also `optional (X, any number of (S, X), S)`, which is the same thing;
- a `separated by` list joined to hand-written copies, other than by a
  repetition of `(S, X)` just after it or of `(X, S)` just before it;
- the empty text, where the list is `optional` as a whole and its item may be
  empty.

## Snippets and modules (SAFEX23)

```rust
use safex_lang::{compile_with, MemoryLoader, Modules, Options, Parameters};

let mut library = MemoryLoader::new();
library
    .insert(
        "acme/dates",
        "snippet date:\n    capture year: exactly 4 of digit\n    \"-\"\n    capture month: exactly 2 of digit\n",
    )
    .unwrap();
let source = "\
use date from \"acme/dates\"

pattern due:
    anywhere in the text
    capture day: date
";
let pattern = compile_with(
    source,
    None,
    &Parameters::new(),
    &Options::default(),
    &Modules::from_loader(&library),
)
.unwrap();
assert_eq!(pattern.replace("2026-12", "{day.month}/{day.year}").unwrap(), "12/2026");
```

A use means exactly its steps written there: the linker writes them out and
then every check runs on the result. Its captures are returned, qualified
(`day.year`), only when the use is the whole body of a capture.

Pass a `Lock` (`Modules::pinned`) to require the SHA-256 of every module; it is
compared before the module is parsed. `check_snippet` lints one snippet alone.
`explain_with` lists the modules read and whether they were pinned.

A standalone `check_snippet` result is a lint, not permission to skip checks at a
join. Compilation links first and checks the complete result. Separately valid
fragments can compose into ambiguity, a forbidden capture placement or an
expansion-budget refusal. `lower_ir` likewise returns inert public IR; it still
requires the VM's checked constructor before execution. The finite
`composition_joins` regressions check these boundaries and an owned refusing
loader. They do not establish the proposed cross-frontend provenance composition.

A loader must read at most `max_bytes + 1` bytes and must not block
indefinitely; the core cannot time it out. See SAFEX23 §12 for what has and has
not been shown.

## What it cannot do yet

These parse and are explained, but compiling them returns `SFX-NYI-001`:
`the same text as`, `nested` with longer delimiters or other content than one
character set, `the same NAME`, count comparisons, `a run of
the same character`, `all of`, `except` between things that are not both sets,
`ignoring case (Unicode)`, `each line (Unicode line breaks)`,
`a line starting with`, and a capture inside `optionally wrapped in`. Front-end
composition (SAFEX23 §8) is not implemented.

## Grouping and binding

- Parentheses group steps: `(digit, "x")`.
- A suffix (`as a whole word`, `, except`, `, repeated, separated by`) applies
  to everything before it in its step: `between 1 and 2 of "a" as a whole
  word` checks the word around the repetition. Parenthesize to bind tighter.
- `one of` takes every following comma-separated literal. Put it in
  parentheses if a literal step follows on the same line.
- The branches of an inline `either X or Y` cannot use the set operator `or`.

## Limits and stack

Source is at most 64 KiB and 16,384 tokens by default (hard ceilings 1 MiB and
65,536), nesting at most 32, and lowering is charged against the VM's node,
character-range and program-size budgets as it goes. One `explain` call
compiles at most 64 patterns, shares 32,000,000 ambiguity-check steps between
them, writes at most 256 diagnostics and at most 256 KiB of report
(`ExplainLimits::max_report_bytes`); it names at most 32 captures of a pattern
and says how many more there are. What it skips is marked `NOT ANALYSED` or
`NOT SHOWN`. It says `issues: none found` about a pattern only when all of it
was analysed and the file as a whole is accepted.

The parser and the tree walks recurse, to a depth the nesting limit bounds.
Call this crate with at least **256 KiB** of stack in a release build, or
**2 MiB** in a debug build.

## What lexical safety does not catch

Invisible, bidi, format, control and blank-drawing characters are refused.
The look-alike warning is a heuristic, not Unicode's confusable tables
(UTS #39): it sees mixed Latin, Greek, Cyrillic, Armenian and Cherokee
letters, a short list of letters that read as ASCII, and unusual spaces. It
does not see look-alikes within one script (`rn` and `m`, `l` and `I`,
`0` and `O`, dotless `ı`, Latin `ɑ`, Roman numeral characters), words written
wholly in another script that are not on its short list, other scripts such as
Lisu, combining marks, or what a particular font does.
It also looks only at one literal or character at a time.

## Evidence

Tested, not proved. SAFEX21 §12 lists each claim's status; all are `not-live`
or modelled.

```sh
cargo test -p safex-lang
# A long fuzz run, about ten minutes per campaign:
SAFEX_FUZZ_SECONDS=600 cargo test --release -p safex-lang --test fuzz_targets \
    long_ -- --ignored --nocapture
```

Fuzzing uses the repository's own engine (VER06,
`coding_adventures_test_bootstrap::fuzz`), on stable Rust. The two targets,
`parse_source` and `parse_modules`, and the seeds in `tests/fuzz_seeds/` are
in `tests/fuzz_support/targets.rs`; the campaigns that drive them are in
`tests/fuzz_targets.rs`. A short campaign of each runs with the tests.

No test passes or fails on how fast the machine is. Work is bounded by the
bytes asked of the allocator and by a count of front-end steps against the
size of the source (`tests/support/work.rs`). The count sees only the scans
and walks that say so: a new loop that does not, and time spent inside the
shared lexer and parser or the VM, is not measured. A watchdog of 600 seconds
per test is only there so that a loop with no end fails instead of hanging.

To re-run an input, or count what a directory of inputs reaches, use the
`replay_corpus` example. It is not a test: without both settings it exits with
status 2 and says why. It reads only regular files of at most 2 MiB. On
macOS, iOS, FreeBSD, Linux and Android (on the processors named in
`tests/fuzz_support/targets.rs`) the open itself refuses a link and does not
wait on a pipe; elsewhere, Windows included, a name swapped mid-run for a pipe
can block it. Links in the directory part of the path are always followed.

```sh
SAFEX_FUZZ_REPLAY=DIR SAFEX_FUZZ_TARGET=parse_source \
    cargo run --release -p safex-lang --example replay_corpus
```

The `observe` feature, which only the crate's own tests and examples turn on
(through its dev-dependency on itself), reports what
the front end did with an input; that is the engine's coverage signal.

The generated tables in `src/_tokens.rs` and `src/_grammar.rs` follow the
grammar files: `SAFEX_REGENERATE=1 cargo test -p safex-lang --test grammar`.

Replacement-template source is subject to the compiled `max_input_bytes` limit
before it is parsed, including on a call that would find no matches. The root
source also counts toward `max_total_source_bytes` and is admitted before parsing.

Host parameter input has separate bounds: `Options::max_parameters` defaults to
256 entries, `max_parameter_name_bytes` to 64 KiB per key, and the existing
`max_parameter_bytes` to 4 KiB per value. Count and key lengths are admitted
before module/source work; value lengths are checked before linking, cloning,
lowering or explaining them. Parameter names in diagnostics are quoted with a
bounded prefix. Unknown-name lookup uses borrowed declarations, and its
retained diagnostic count is bounded by the admitted map. All compile, IR,
snippet and explain entry points share these checks. Explanation returns a
typed refusal on parameter input-budget exhaustion before building its report.

See [standalone qualification](QUALIFICATION.md) for source/review evidence,
completed checks and the owner-approved dependency exception scoped to this
crate's test oracle.

Both platform BUILD files begin with the package capability scan. The
[qualification record](QUALIFICATION.md) distinguishes local scan coverage,
separate dependency-interface review and final-head platform CI.
