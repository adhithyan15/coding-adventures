# SAFEX20: SafeX v1, a readable pattern language

## 0. Status and scope

**Status: proposed.** This is a language specification, written before any
implementation, as the repository requires. A first front end exists (§15);
a construct listed there as implemented still carries no live claim.
Each construct in this spec is a requirement on an implementation, not
a claim about the current `regex-engine` crate.

This spec defines the SafeX v1 **source language**: what a pattern looks like,
what it means, and what the compiler must report about it. Everything else is
inherited from [SAFEX00](SAFEX00-checked-pattern-language.md) and is not
restated here:
- the checked-construction boundary (`CheckedPattern`);
- the independent resource budgets;
- typed failure that never becomes "no match";
- the rule that there is no fallback to another engine.

The v1 readable source and the existing v0 compact notation (SAFEX00 §"Initial
accepted profile") lower to one checked core and are governed by one set of
limits.

**Architecture: SafeX is one front end over the SafeX VM.** The engine is a
separate layer, [SAFEX21](SAFEX21-pattern-vm.md): a pattern IR, a VM
instruction set and their validators. SafeX v1 is the reference front end and
compiles to that IR. Other syntaxes, and existing regex dialects, can compile
to the same IR. Safety (bounded work, typed failure) belongs to the VM and
cannot be weakened by any front end. Readability (scope, unambiguity, which
constructs exist) belongs to this language. SafeX's declared policies are in
SAFEX21 §4.2: leftmost-longest matching, rejecting ambiguity, a required scope,
no captures in repetition and no lazy repetition.

**Standard library: SAFEX22 (standard built-ins).** The named sets in §4.4
are a minimum. Primitives that people rewrite by hand (numbers, identifiers,
dates, versions, addresses and others) are specified in
[SAFEX22](SAFEX22-standard-built-ins.md).

**Evidence status.** Parts of this spec are implemented (§15). Every
guarantee in it is still a design requirement, and its evidence status is tracked
in [SAFEX21 §12](SAFEX21-pattern-vm.md#12-evidence-status). No claim here may
be published as safe or verified until its VER evidence has passed.

**Order of work (decided 22 December 2026).** v1 is finished in Rust first:
language, compiler, checks, engine and evidence. Node, Python and Ruby then get
**native extensions of that same Rust core** through the repository's existing
bridges. There are no independent ports. One engine means one body of evidence.
This matches SAFEX00's rule that other languages are gated on the Rust proof.

## 1. What SafeX v1 is: five commitments

These commitments come from the project owner (22 December 2026). Every later
section traces back to them, and a change that weakens one needs an explicit
spec revision.

| ID | Commitment | What it requires |
|---|---|---|
| `SFX-P1` | **Readable.** Someone who has never learned regular expressions can read a pattern and say what it matches. | Words instead of symbols that must be memorized. Every bound states whether it is inclusive. No construct changes meaning with context or flags |
| `SFX-P2` | **Unambiguous.** Every construct has one meaning, and a pattern gives a given text at most one result. | The compiler proves unambiguity (§7) or stops with an error that shows the two competing readings and how to choose. A split that cannot change any result is reported as a warning |
| `SFX-P3` | **Safe by construction.** The jobs regexes are used for are available through constructs that cannot run away. | Linear-time matching with stated factors (§9). Every resource is budgeted. Exhaustion is a typed error, never a hang |
| `SFX-P4` | **Not a drop-in replacement for regexes.** | SafeX targets the common jobs (aimed at about 99% of real patterns, to be measured, §12). It does not accept every regex or reproduce regex quirks. What it leaves out stays ordinary regex, visibly (§10) |
| `SFX-P5` | **A compiler that tells you what is wrong.** | Before anything runs, the compiler reports what the pattern means, its cost class and bounds, and every issue it finds, with stable IDs, spans and suggested fixes (§8). The same analysis can be pointed at an existing regex |

## 2. Why: the evidence behind the design

The project's own CodeQL history motivates every choice below. Between March
and December 2026 the repository received 43 ReDoS alerts: 30 JavaScript or
TypeScript polynomial, 11 Ruby polynomial and 2 Python exponential. They
spanned 19 packages, and fixing them took 11 commits. The source of 42 patterns
was recovered at the alert commit:
- **0 of 42** use backreferences or lookaround. Every one was a regular
  expression that a linear-time engine would have run safely.
- **20 of 43** came from two neighbouring parts that can match the same
  characters, as in `^(={1,6})\s+(.+)$`. This is ambiguity, a readability
  bug before it is a performance bug (`SFX-P2`).
- **11 of 43** came from a run anchored only at the end and searched from
  every start, as in `\s+$`.
- The fixes usually replaced the regex with hand-written loops. Safety
  was bought by giving up readability.

Two further bug classes shape the design even though CodeQL's ReDoS rules do
not flag them:
- **Mode-dependent anchors.** In Ruby, `^` and `$` match at every line
  boundary, so `/^\d+$/` accepts `"123\n<script>"`. In Python, `$` also matches
  before a final newline.
- **Regex injection.** `new RegExp(userInput)` lets input supply
  metacharacters.

## 3. Lexical structure

The surface syntax is defined by `code/grammars/safex/safex.tokens` and
`code/grammars/safex/safex.grammar`. They are parsed by the repository's
shared grammar-driven lexer and parser (Rust `grammar-tools`, `lexer` and
`parser`). **No hand-written SafeX lexer or parser is permitted.** The
grammar below is normative; the grammar files must implement it exactly, and
divergence is a spec bug.

- **Encoding.** UTF-8. A byte-order mark is rejected.
- **Invisible and look-alike characters.** Raw bidirectional controls and
  Unicode default-ignorable characters (zero-width characters, for example)
  are rejected anywhere in source. Inside a literal they may be written only
  as `\u{…}` (`SFX-LEX-002`), so a pattern cannot read one way and match
  another. `explain` warns on a literal that mixes scripts or contains a
  confusable character. Every rendering of a diagnostic, typed error, witness
  or `explain` report escapes control, bidi and default-ignorable characters
  wherever it echoes source text, a witness, foreign regex text or a
  parameter value.
- **Layout.** The token file uses `mode: indentation`. A block is introduced by
  a line ending in `:` and contains the more-indented lines that follow.
  Indentation is spaces only, and a tab in leading whitespace is an error.
- **Comments.** `#` to the end of a line, outside string literals.
- **Keywords.** Lower-case English words (§4). Keywords are reserved and
  cannot be capture or parameter names.
- **Names.** `[a-z][a-z0-9_]*`, used for patterns, captures and parameters.
- **String literals.** Double-quoted. The only escapes are `\"`, `\\`, `\n`,
  `\t` and `\u{H…}` (1–6 hex digits naming a Unicode scalar value). Every
  other backslash sequence is an error. Inside a literal, **every character
  stands for itself**: `"."` is a full stop, and `"a+b"` is three characters.
  There are no metacharacters anywhere in SafeX.
- **Numbers.** ASCII decimal digits only, parsed with checked arithmetic and
  capped by budgets (§9).

## 4. The language

### 4.1 Files and patterns

```ebnf
file          = { parameter_decl | pattern_decl } ;
parameter_decl= "parameter" , name , NEWLINE ;
pattern_decl  = "pattern" , name , ":" , NEWLINE , INDENT , scope , steps , DEDENT ;
steps         = step , { step_sep , step } ;
step_sep      = NEWLINE | "," ;
```

A pattern is a **scope line** followed by **steps** that must match one after
another. Steps may be written one per line or separated by commas on one line.
The two forms mean the same thing.

### 4.2 Scope is mandatory

```ebnf
scope = ( "whole text"
        | "anywhere in the text"
        | "at the start of the text"
        | "each line"
        | "each line (Unicode line breaks)" ) , NEWLINE ;
```

Every pattern states where it applies. A missing scope is error
`SFX-SCOPE-001`. That is how SafeX is designed to remove the "forgot `^`" and "`$` before a
newline" bug classes.

- **`whole text`** — the steps must account for the entire input.
- **`anywhere in the text`** — a search. The result is the leftmost match
  (§6.3).
- **`at the start of the text`** — the match must begin at offset 0 and may
  end anywhere.
- **`each line`** — the input is divided at line breaks (§4.4), and the steps
  must account for one entire line. The operation then applies per line, and
  a line never includes its line break.

Inside steps, the explicit positions `start of line`, `end of line`, `start of
text` and `end of text` are available. Their meaning never depends on a flag:
- `start of line` is offset 0, or the position right after a line break
  (§4.4).
- `end of line` is the end of the text, or the position right before a line
  break.
- The position between the CR and the LF of a CR LF is neither.

`each line (Unicode line breaks)` is a variant scope in which `line break`,
`start of line`, `end of line` and `rest of line` all use `unicode line
break`, and `any character except a line break` also excludes U+0085, U+2028
and U+2029. Without the variant, the ASCII definitions apply everywhere.

### 4.3 Text

| Construct | Meaning |
|---|---|
| `"text"` | Exactly these characters |
| `"text" ignoring case` | These characters with ASCII letters matched in either case. Non-ASCII characters are matched exactly |
| `"text" ignoring case (Unicode)` | These characters under Unicode simple case folding, with the version pinned with the engine. `explain` warns when a non-ASCII character can fold into an ASCII literal; for example U+212A KELVIN SIGN folds to `k`, so `"key"` would match `"\u{212A}ey"` |
| `the text of NAME` | The value of parameter `NAME`, matched literally (§4.10) |

### 4.4 Characters

A **character** is one Unicode scalar value. The closed library of named
character sets is:

| Name | Exactly |
|---|---|
| `digit` | `0`–`9` (ASCII only) |
| `ascii letter` | `A`–`Z`, `a`–`z` |
| `uppercase ascii letter`, `lowercase ascii letter` | `A`–`Z`; `a`–`z` |
| `letter` | Unicode general category L (any language) |
| `uppercase letter`, `lowercase letter` | Unicode Lu; Ll |
| `space` | U+0020 only |
| `tab` | U+0009 only |
| `whitespace` | U+0009, U+000A, U+000B, U+000C, U+000D, U+0020 (ASCII whitespace) |
| `unicode whitespace` | The Unicode White_Space property |
| `hex digit` | `0`–`9`, `A`–`F`, `a`–`f` |
| `any character` | Any Unicode scalar value |
| `any character except a line break` | Any Unicode scalar except U+000A and U+000D |

A **line break** is U+000D U+000A, a single U+000A, or a single U+000D. A CR
immediately followed by LF is always one line break, never two. Because the
choice is fixed by the input, it is never ambiguous. `line break` is a step,
not a character set. This matches `any character except a line break`, so no
`rest of line` or `each line` value can contain a CR or an LF. This removes
CR/LF line splitting only. It does **not** neutralize other control
characters (for example ESC sequences aimed at terminals, or NUL), nor
U+0085, U+2028 and U+2029 for consumers that treat them as line breaks.
Values must still be escaped for wherever they are written.

U+0085, U+2028 and U+2029 are **not** line breaks by default. A pattern that
needs them uses `unicode line break`, which adds those three. `explain` warns
when a `rest of line` capture could contain one of them, because JavaScript
and other consumers treat them as line terminators.

Sets combine in two ways:
- **Explicit sets:**
  - `one of "a", "b", "-"` — the listed characters, each literal of length 1.
  - `from "a" to "z"` — an inclusive range of scalar values, with `from ≤ to`.
- **Set operators:** `SET or SET` (union) and `SET except SET` (difference),
  for example `letter or digit or "_"` and `any character except one of "<", ">"`.

A set used as a step matches exactly one character.

### 4.5 Repetition

| Construct | Meaning |
|---|---|
| `optional X` | X zero times or once |
| `exactly N of X` | X exactly N times |
| `between M and N of X` | X at least M and at most N times, **both inclusive** (`M ≤ N`) |
| `at least N of X` | X N or more times |
| `at most N of X` | X 0 to N times, inclusive |
| `any number of X` | X zero or more times |
| `X, repeated, separated by S` | One or more X with S between consecutive items, never before the first or after the last. May be bounded: `between 1 and 10 of X, separated by S` |

**A separated list must split one way only** (§7.5). An item that can hold a
text matching S is a compile error.

Plural conveniences are defined exactly:
- `digits` means `at least 1 of digit`.
- `letters` means `at least 1 of letter`.
- `ascii letters` means `at least 1 of ascii letter`.
- `spaces` means `at least 1 of space`.
- `whitespace run` means `at least 1 of whitespace`.

They are expansions, not new constructs.

### 4.6 Choices

```ebnf
choice = "either" , ":" , NEWLINE , INDENT , branch , { "or" , branch } , DEDENT
       | "either" , step , "or" , step , { "or" , step } ;
```

A choice matches exactly one of its branches. The branches must not be able to
match the same text at the same position (§7), so branch order never matters
and there is no "first alternative wins" rule to learn.

### 4.7 Spans of text

| Construct | Meaning |
|---|---|
| `rest of line` | Characters up to, not including, the next line break or the end of the text |
| `rest of text` | Every remaining character |
| `text up to X` | The characters from the current position to the **first position at which an occurrence of X begins**. X is not consumed and must follow as a step |
| `text up to and including X` | The same span, then that occurrence of X |

**What X may be.** In v1, X is a finite set of non-empty literals. It may be
anchored, as in `a line starting with "name:"`, which means `start of line`
followed by the literal. A set must be all anchored or all unanchored.

**No member may be a prefix of another, or occur anywhere inside another**
(`SFX-PRIM-004`). The rule compares the bare literals, ignoring anchors.
Two things follow:
- the occurrence that begins first is unique in length;
- an occurrence that begins earlier also ends no later.

So deciding "first" never needs to look past the delimiter.

**How it is matched.** The delimiter test is computed once per position,
through a lookahead window of the longest literal (SAFEX21 §5.3): "does an
occurrence begin here?". A thread at `text up to X` stops where the answer is
yes, and otherwise consumes one character. Because the answer depends only on
the position, never on where a thread started, threads are designed to merge safely,
and each position is examined once (cost factor 1). Two designs are
non-conforming:
- a separate forward scan for each candidate start, which is quadratic, for
  example `anywhere in the text` with `"<", text up to ">"` on `"<<<<…"`;
- one automaton state shared by threads that started at different places,
  which silently loses matches (SAFEX21 §5.3 gives the counterexample).

Both inputs are part of the evidence in §12. Overlapping literals are handled
correctly: with X = `"aa"` and input `"aaa"`, the first occurrence begins at
offset 0, so the span is empty. Under `each line`, the window stops at the end
of the current line.

**What it replaces.** This covers the common uses of lazy quantifiers
(`.*?`). Patterns built from it still go through the §7 checker; nothing is
exempt. SafeX has no greedy or lazy modifiers. A general step as X (for
example `text up to (digits, ";")`) needs an automaton-difference
construction under `max_determinization_states`. It is a later revision, not
v1.

**Implementation status (`safex-vm`, M3).** `text up to` and
`text up to and including` exist in the IR as `ScanUpTo` with a set of literal
stops (SAFEX21 §3.3). Anchored stops (`a line starting with`) are not
implemented. The IR does not require `X` to follow a `text up to`: the node
means "up to the first position where a stop begins" whatever comes next, and
"X must follow as a step" is a rule for the SafeX front end.

### 4.8 Captures

```ebnf
capture = "capture" , name , ":" , step , [ "," , "trimmed" ] ;
```

- Capture names must be unique within a pattern (`SFX-CAP-001`). There are no
  numbered groups.
- `trimmed` removes leading and trailing `whitespace` from the captured
  value. It changes what is returned, not what is matched.
- A capture referred to by `the same text as`, `the same NAME`, `the same
  count of` or `at least as many … as` must not carry `trimmed` or any other value-changing modifier
  (`SFX-PRIM-007`). Equality always compares the raw captured text.
- **A capture inside any repetition that can match more than once is an
  error** (`SFX-CAP-002`), whether the repetition is bounded or unbounded.
  This includes `X, repeated, separated by S` and `nested … containing X`,
  which can match once per item or per level. An
  `optional` capture is allowed: it is either present or absent. Regexes
  silently return only the last occurrence, which is a classic surprise. The diagnostic suggests the fix: describe one item as its own
  pattern and use the `find all` operation (§11), which returns every
  occurrence within the iteration budget. It is reported once for each
  capture, and names the capture.

### 4.9 Job primitives: what the hard regex features are used for

Each primitive replaces the common uses of a regex feature that cannot be
matched in linear time in general (lookaround, backreferences, recursion,
conditionals, atomic groups). Each has an explicit bound, and §9 gives its
cost factor.

| Primitive | Replaces | Restriction |
|---|---|---|
| `all of:` block of steps | Stacked lookaheads (`^(?=.*\d)(?=.*[A-Z]).{8,}$`) | Each branch must account for the same span. Compiled as an intersection; see §9 for the size budget |
| `X, except Y` | `(?!foo\b)\w+` exclusions | Y is a set of texts. Compiled as a difference under the determinization budget |
| `X as a whole word`, or `X as a whole word, where word characters are SET` | `\b`, `(?<![\w-])name(?![\w-])` | Checks one character on each side. The default word set is `ascii letter or digit or "_"`, written out in `explain` |
| `after X` / `not after X` | Lookbehind | X has a fixed maximum length, at most `max_context_chars` |
| `before X` / `not before X` | Lookahead used as a boundary | Same bound as `after` |
| `capture NAME: one of …` then `the same NAME` | `(['"]).*?\1`, `\d{4}([-/.])\d\d\1\d\d` | NAME's set is finite, at most `max_choice_expansion` |
| `capture NAME: count of X` then `the same count of X as NAME`, or `at least as many X as NAME` | `r(#*)".*?"\1`, Markdown fences | The count is at most `max_counter_value`. In v1 counters are implemented **by expansion** into one branch per count, charged to `max_choice_expansion` and therefore to `P`. There is no counter register and no unstated factor |
| `the same text as NAME` | `<(\w+)>…</\1>`, heredoc terminators | The restrictions are in §7.3 |
| `a run of the same character, at least N long` | `(.)\1{2,}` | Compares each character with the one before |
| `nested OPEN and CLOSE, at most D deep, containing X` | `(?R)`, balancing groups | D is at most `max_nesting_depth_match`. Unbounded nesting is a grammar, not a pattern (§10) |
| `optionally wrapped in OPEN and CLOSE: X` | `(\()?\d+(?(1)\))` | Expanded into two branches |

**`except` removes spans, not places.** `X, except Y` matches a span that `X`
matches and that is not, as a whole, one of the texts of `Y`. Its match policy
is that of any step: among the spans it allows, leftmost-longest chooses. So in
`anywhere in the text` and `at the start of the text`,
`ascii letters, except "foo"` on `"foo"` finds `"fo"`: the span `foo` is
excluded and a shorter one is not. The regex form avoids this with `\b`. To
exclude whole words, write `X as a whole word, except Y`.

The warning is `SFX-PRIM-010-W`. It is given when an `except` in one of those
two scopes is not held in place by other steps and one of its excluded texts
still gives a match when the block is tried on it, together with the position
tests and windows written next to it; it shows that text and the part found. A
step holds if it cannot match the empty text. In a search the block needs one
before it and one after it (a step after it alone still lets the start move:
`"oo;"` is found in `"foo;"`); at the start of the text, one after it. The
tests next to the block are judged by the VM: a whole-word guard of negated
windows finds nothing, and "not a word boundary" after the block still finds a
part. A span found this way is an example for that trial only. The whole
pattern may find something else: with `optionally "f"` before the block,
`"foo"` warns with `"fo"` and the whole pattern finds all of `"foo"`.

**The limit of the trial.** It has the excluded text and nothing around it,
so a test that rejects there may pass in a longer text. A trial that finds
nothing is therefore run again without the tests before the block, and
without the windows after it that are positive or hold a position test. In a
search with no consuming step before the block, the second run also looks
for a part that starts later in the excluded text, if no test is next to the
block on that side or one of those tests is a positive window. If that finds
a part, the warning carries no span: it says the answer depends on the
surroundings. The cases tested are "not a word boundary" and a positive
window before the block, a positive window after it, and a negated window
after it that holds a word boundary, and in a search with nothing before the
block, a later-starting part followed by a positive window. The warning is a
heuristic, and its absence does not show that no part of an excluded text
can be found.

The nodes copied for all trials of one call are counted against one
`max_compile_steps`. When it is spent, each further `except` that is not held
in place is reported as not analysed.

An `except` inside a repetition is not followed:
in `whole text`, one or more rounds of `ascii letters, except "foo"` still match
`"foo"`, as two rounds, with no warning.

No compile reports this warning yet. In `safex-vm` only the separate function
`except_prefix_traps` does, and a caller has to ask.

**Implementation status (`safex-vm`).** `except` exists where `Y` is a list of
literals (a literal, or a choice of such lists). It is built at compile time as
the product of `X`'s program with the keyword trie of `Y`, and uses only
instructions the VM already has, so matching costs what it costs anywhere else
(`K` = 1). Any other `Y`, and `all of`, are not implemented (`SFX-M1-001`), and
neither is `except` in a pattern with `the same text as`. The ambiguity check
reads the product and also checks `X` and `Y` each as a whole-text pattern, on
the same budgets, for branches that overlap; inside a block, which branch of
`X` matched is otherwise not part of the result. That check takes every
position test inside the block to pass, so a side that overlaps only that way
is not analysed (`SFX-LIM-007`). The SafeX front end does not lower to this
form yet.

Atomic groups and possessive quantifiers have **no** SafeX equivalent, and none
is needed: they exist to stop backtracking, and the engine is designed never to backtrack.

### 4.10 Parameters: outside text is always literal

A pattern may declare `parameter NAME` and use `the text of NAME`. The value
is supplied when the pattern is instantiated, and it is **always matched
literally**: a parameter value is never parsed as SafeX, and no character in
it has any special meaning.

**Instantiation is a checked construction.**
- Instantiating a parameterised pattern produces a **new** `CheckedPattern`
  by re-running every value-dependent check: the ambiguity check, every
  expansion and determinization, and every budget.
- It fails closed with the same typed errors as compilation. For example,
  `letters, the text of sep, letters` is ambiguous when `sep` is empty or a
  letter, and that instance is rejected.
- A value is checked against `max_parameter_bytes` before it is used.
- The empty value is permitted only if the instance passes every check.
- `explain` on an uninstantiated pattern lists which checks are deferred to
  instantiation.

**What this does and does not prevent.** Parameters remove the *need* to
build patterns from strings. They do not make string-building impossible:
host code that concatenates untrusted text into SafeX **source** is still
injectable, because a `"` or a line break ends the literal. So:
- every binding must expose a typed builder and the parameter API, and
  document source concatenation as unsafe;
- the migration CI rule (§13) flags SafeX source built from non-constant
  strings.

## 5. An example, end to end

The flagged pattern behind CodeQL alerts 70 and 71 was
`^#\s*@(\w+)\s*(.*)$`. A word-for-word translation into SafeX is:

```safex
pattern magic_comment:
  each line
  "#", optional spaces, "@"
  capture name: at least 1 of ascii letter or digit or "_"
  optional spaces
  capture value: rest of line
```

The compiler rejects it and reports two ambiguities, both present in the
original regex but invisible there:

```text
error[SFX-AMBIG-001]: two neighbouring steps can match the same text
  --> magic.safex:4-6
   |   capture name: at least 1 of ascii letter or digit or "_"
   |   ...
   |   capture value: rest of line
   = the line "#@ab" can be read two ways:
       name = "ab", value = ""    or    name = "a", value = "b"
   help: require a separator between the name and the value

error[SFX-AMBIG-001]: two neighbouring steps can match the same text
  --> magic.safex:5-6
   |   optional spaces
   |   capture value: rest of line
   = the line "#@a x" can be read two ways:
       value = "x"    or    value = " x"
   help: trim the value, or require it to start with a non-space
```

The regex hides both by its greedy rule: `\w+` takes as much as it can, then
`\s*` does. A reader has to simulate the engine to know what the code
returns. In SafeX, the author states the intent:

```safex
pattern magic_comment:
  each line
  "#", optional spaces, "@"
  capture name: at least 1 of ascii letter or digit or "_"
  either:
    end of line
  or:
    spaces
    capture value: rest of line, trimmed
```

A space is not a name character, so the name ends exactly where it must. The
spaces before the value can still be divided between `spaces` and `value` in
several ways, but `trimmed` gives every division the same result, so the
pattern is unambiguous in the sense of §6.2. `explain` then reports:

```text
pattern magic_comment (each line)
  reads: a line that is "#", optional spaces, "@", then a name of ASCII
         letters, digits and "_"; then either the end of the line, or one or
         more spaces and a value: the rest of the line, trimmed
  captures: name (1 or more characters); value (only in the second form)
  cost: linear; at most P × (line length + 1) steps per line, where the
        compiler prints P
  issues: none
```

## 6. Meaning

### 6.1 Denotation

Each step denotes a relation between an input position and a set of possible
end positions, each with a capture assignment. Concatenation composes these
relations, a choice takes their union, and repetition is the usual least
fixed point. The intersection, difference, context, equality, counter and
nesting primitives are defined over the same relation, so that each preserves
regularity under its bound (§9). The formal definitions go in the companion
oracle spec. An independent reference interpreter written from that spec is
the conformance authority, as SAFEX05 and SAFEX10 are for v0.

**Repetition rounds.** Every round of a repetition is a step of the
derivation. A round may match empty. Results that differ only by the branch
taken in an empty round are different results (§7).

### 6.2 Unambiguity

A pattern is **unambiguous** when, for every input, every start position and
every matched span, all derivations of that span produce **the same result**:
the same capture values, after modifiers such as `trimmed`. Derivations that
differ only in which step consumed characters that no capture returns are
harmless and allowed. Derivations that would return different values are an
ambiguity, which is the bug `SFX-P2` exists to remove. The compiler accepts
only unambiguous patterns (§7).

### 6.3 Which match is returned

- **`whole text` and `each line`:** a match exists or it does not. By
  unambiguity, its captures are unique.
- **`at the start of the text` and `anywhere in the text`:** the match with
  the leftmost start; among matches with that start, the **longest**. This is
  leftmost-longest, the POSIX rule, but in SafeX it never needs explaining:
  constructs that would make "longest" surprising (lazy text) are written as
  `text up to X`, which ends at the first occurrence of X by definition.

No SafeX rule depends on the order in which branches or steps are written.

**The one exception is not SafeX source.** The pattern IR also has a
`leftmost-first` policy, in which the order of branches decides (SAFEX21
§4.2). A `.safex` pattern cannot select it. It exists for front ends whose
input already means "the first one wins": the token table of a lexer, and the
regex front end. Such a pattern has **not** passed the check of §7 and must
not be described as unambiguous.

## 7. The ambiguity check

### 7.1 What is checked

The compiler treats the pattern as a transducer from an input span to its
result (§6.2), and decides whether any span has two derivations with
different results. That is the functionality test for finite transducers,
done with the standard squared-automaton construction. It is decidable and
needs time and space polynomial in the size of the **expanded** automaton.
Because of `except`, `all of`, choice expansion and `nested`, that size can
itself be exponential in the source text, so the claim is not "polynomial in
pattern length". The check is
charged to a new budget, `max_ambiguity_check_steps`. Exhausting it is error
`SFX-LIM-007`, and the compiler fails closed: it never accepts a pattern it
has not checked.

### 7.2 What the diagnostic contains

For every ambiguity found, the diagnostic shows:
- the two steps involved, with their spans;
- a **shortest witness** text with both readings;
- at least one suggested rewrite that removes it.

The kinds are below. Each is an **error** when the two readings give
different results (§6.2). It is a **warning** (the same ID with a `-W` suffix)
when every reading gives the same result. A warning does not block compilation,
but `explain` always shows it, because a reader may still find the pattern
unclear.

| ID | Kind | Typical cause |
|---|---|---|
| `SFX-AMBIG-001` | Neighbouring steps overlap | `optional spaces` before `capture value: rest of line` |
| `SFX-AMBIG-002` | Choice branches overlap | `either digits or "1"`. Always an error, because which branch matched is part of the result |
| `SFX-AMBIG-003` | A repeated step can split its own text in more than one way | `any number of (optional "a")`; `at least 1 of (digits)` |
| `SFX-AMBIG-004` | A separator can also occur inside an item | `letters, repeated, separated by optional "-"` |

**Separated lists are stricter** than this table: §7.5 makes a list that can
be split two ways an error even when both readings return the same result.

### 7.3 `the same text as`: restrictions and open proof obligation

Equality is the one primitive that is not a regular construction, so v1
restricts it tightly:

1. **The compiler derives the length bound.** It computes NAME's maximum
   length from the capture's own structure, and rejects a capture it cannot
   bound or whose bound exceeds `max_same_text_length` (`SFX-PRIM-005`). An
   author's statement of a length is never trusted on its own.
2. **Derivation-level unambiguity before the capture.** Result-unambiguity
   (§6.2) is not enough. Every step from the start of the match up to and
   including the capture must be unambiguous **at the derivation level**, so
   each matched span has exactly one derivation. Harmless splits (`-W`
   warnings) before the capture become errors (`SFX-PRIM-006`). Together with a
   fixed start (item 3), the raw-text rule (`SFX-PRIM-007`), the §7
   result-unambiguity check and the fail-closed approximation (item 5), this
   means a state never holds two derivations with different captured text. That is
   what makes the `K = max_same_text_length` factor in §9 hold. Several
   capture ends may still be live during the scan, one per state.
3. **Fixed start only.** It is allowed only in `whole text`, `at the start of
   the text` and `each line` scope, and only through operations that evaluate
   one candidate start: `matches` and `find`. `find all`, `split`, `replace`
   and `anywhere in the text` all evaluate many candidate starts, so they are
   rejected for such patterns: a search scope at compile time
   (`SFX-PRIM-003`), and the other operations whenever they are called
   (`SFX-OP-001`, SAFEX21 §4.3). v1 defines no exception.
4. **The capture must be present.** NAME must be captured on every path that
   reaches `the same text as NAME`. An `optional` or branch-only capture used
   by an equality is rejected at compile time (`SFX-PRIM-008`).
5. **How the §7 checker models it.** The checker replaces `the same text as
   NAME` with a fresh copy of NAME's own sub-language. That is an
   over-approximation: if the approximated pattern is unambiguous, so is the
   real one. If the approximation is ambiguous, or cannot be built within the
   budget, the pattern is rejected. The check fails closed.

Lifting restriction 3 requires a proof that equality checks for different
starts cannot interfere, or a separately budgeted algorithm. Either is a spec
revision.

### 7.4 Implementation status (`safex-vm`, M2 and M3)

The check of §7.1 exists for the node kinds `safex-vm` implements. The claim
stays `not-live` (SAFEX21 §12): it has tests and no proof. It makes these
points of §7 exact, or falls short of them:

- **What a result is.** The captures, and, per `SFX-AMBIG-002`, which branch
  of a choice matched a piece of text. Two branches of one choice that match
  the same text at the same place are an error even with no captures. Branch
  choices that differ only because the branches match *different* text (for
  example `("a" | "ab") ("c" | "bc")` without captures) are not.
- **`text up to`.** The check reads each `ScanUpTo` written out as its
  automaton, so it judges the scan by what it matches and refuses nothing for
  using one. That a stop begins where a reader left the scan is a condition on
  the text which the search carries forward until the text settles it. A
  witness may therefore go on past the text the two readings cover, as far as
  the stop. A pattern whose written-out form passes `max_instructions` is "not
  analysed" (`SFX-LIM-007`), never accepted.
- **Kinds.** `001` when the two readings leave the deciding step at different
  positions; `002` for overlapping branches; `003` when one optional or
  repeated step matches the same text twice with different captures.
- **Not yet:** `-W` warnings, and `SFX-AMBIG-004` (the IR has no
  separated-repetition node, so a separator problem that changes a result is
  reported as `001`).
- **Rewrites** are one fixed sentence per kind.
- **`the same text as`.** The checker does exactly this, and nothing
  cleverer:
  1. For each referenced capture, a separate pass requires that everything
     from the start through the capture's end has one derivation
     (`SFX-PRIM-006`). It treats every position test as able to pass, so it
     may refuse more than it must, never less.
  2. It writes the pattern with each comparison replaced by a copy of the
     captured sub-pattern, **without** the captures, position tests and
     windows inside it: a comparison reads only text, so a copy that kept a
     test would not be an over-approximation.
  3. It runs the §7 search on that pattern, whatever the `ambiguity` policy.
     No two results: accepted. Two results: rejected as "not decided"
     (`SFX-LIM-007`), with no witness, because the real pattern may still be
     unambiguous. Out of budget: rejected (`SFX-LIM-007`).
  So some unambiguous patterns are refused. For example, with `a* ` before a
  capture of exactly 1,024 characters the pass of step 1 exceeds its default
  budget; 256 characters are analysed.
- **The other restrictions of §7.3 in `safex-vm`.** NAME must be a capture
  that appears earlier in the pattern (`SFX-IR-005`). `leftmost-first` with
  `the same text as` is rejected (`SFX-IR-007`): priority there would let
  captures, not the text, decide which thread survives.
  `max_same_text_length` defaults to 1,024 characters. A capture of the empty
  text equals the empty text. Under `each line`, the one start is the start
  of each line.
- **`nested`.** `safex-vm` implements less than §4.9: OPEN and CLOSE are one
  character each and differ (`SFX-PRIM-004` if equal); X is one character or
  one character set, and a delimiter is never content even when the set names
  it. So a text has at most one reading and the depth bound is exact.
  `max_nesting_depth_match` defaults to 64. Longer delimiters (`/*`, `*/`)
  and a general X are not implemented (`SFX-M1-001`).
- **Budgets.** `max_ambiguity_check_steps`, default 2,000,000, and
  `max_ambiguity_check_bytes`, default 32 MiB. Literal branches of a choice
  share their prefixes in the search, and other branches are paired only when
  they can start with the same character (or both match nothing), so lists of
  5,000 keywords are checked within the defaults. Large lists of branches that
  are not literals can exceed them.

### 7.5 A separated list splits one way only

`X, repeated, separated by S`, with or without bounds, is read by the engine
as `X (S X)*`. The text is often read again by someone who **cuts it at S**:
a second parser, a `split` call, a log consumer. If the two cuts can differ,
an item can smuggle another item past the first reader (CWE-436, CWE-20).
Comparing captures (§7.1) cannot see this, since a capture cannot sit inside
a repetition.

**The rule.** A list is *split-ambiguous* when some list text T has a reading R
(its items and separators) such that either:
- **cut:** a non-empty piece of T that matches S holds at least one character
  of an item of R; or
- **readings:** T has a second reading whose items are elsewhere in T.

**A sufficient condition.** A separator that is one literal holding, exactly
once, a character no item can hold is safe: every match of it is a separator
of the list. One case lies outside this: where the list may hold no item
(`any number of`, `at most`) and an item may be empty, the empty text is no
item or one empty item, and that is two readings.

A match of S that lies wholly inside a separator does not count: in
`letters, repeated, separated by (either "," or ", ")`, the `,` inside `, `
reaches into no item.

A match of S is a match where it stands: it includes S's look-arounds, so for
`separated by ("-", before digit)` a consumer doing a plain split at the
literal `-` can still cut where this check does not.

A split-ambiguous list is error `SFX-AMBIG-004`, whether or not any captured
result differs. **There is no setting that turns it into a warning.** The
diagnostic points at the item and the separator and shows a short such text
with its two splits, and any characters that must surround it:

```text
error[SFX-AMBIG-004]: this separated list can be split in more than one way: …
   help: the text "0000-00-00" splits two ways:
      as the list reads it: "0000-00-00"
      cut at the separator: "0000" | "00" | "00"
```

**Judged by itself.** The list is judged alone, inside any surrounding text:
characters may stand before it (for `after`) and after it (for `before`). The
steps around the list might rule such text out, so this can refuse a list that
is harmless where it stands; it cannot accept a list it judges that is not. Lists inside an
item, and lists written by snippet expansion, are each judged.

**Lists written out by hand.** `X, any number of (S, X)` is the same list as
`X, repeated, separated by S`, so it is judged the same way. The shape is
looked for in the lowered IR, after snippet expansion, with captures removed
and sequences flattened, so grouping or naming the steps differently does not
hide it. Recognized, inside any step:

- `X, R of (S, X)` and the mirrored `R of (X, S), X`, where `R` is any
  repetition or `optional`, with its bounds;
- further copies of `(S, X)` written out, or repeated again, beside it;
- `optional (X, …)` around the whole list, and `optional` rounds nested in
  one another (`optional (S, X, optional (S, X))`);
- a `separated by` list extended by a repetition just after it,
  `(X, repeated, separated by S), any number of (S, X)`, or just before it.

**Which part is X.** A repeated body written `S, X` does not say where S
ends and X starts, and grouping is gone by the time it is looked at. X can be
any run that the body shares with the text beside it, forward or mirrored,
leaving at least one step for S, where S is more than copies of X
(`digit, optional (digit, digit)` is one digit or three, not a list). Whole
copies of the body are first taken off the side looked at. If what is left is
exactly the run, the run is X. Otherwise something else stands beyond it, and
the run may have taken the end of S with it (`S, X, any number of (S, X)`), so
**every** shorter run is judged too. All these readings must split one way.

**Every repetition is judged from its own side.** Where two repetitions of
one body stand together, `any number of (X, S), any number of (X, S), X, S`,
only the second stands beside `X, S`, and only its view shows the cut that
splits. An earlier version judged the first and skipped a later one it had
already counted, and so accepted lists that split two ways. Judging all of
them refuses more: on 8,000 random written-out forms with two or three
repetitions, accepts fell from 1,227 to 816. Of the 411 newly refused, 281
split one way and 130 split two ways (they had been accepted wrongly); none
was refused for want of budget. A second sample, 120,000 forms with one to
three repetitions compared with every text of up to six characters over `a`,
`b` and `,`: accepts fell from 16,870 to 13,303; no form with one repetition
changed; of the 3,567 newly refused, 2,495 split one way and 1,072 split two
ways; none was refused for want of budget. One accepted form splits two ways
as written, before and after (see "Not recognized").

**Where the repetition was written does not matter** for these two:

- *A list with no terminator.* Take the repetition with everything beside it
  that goes on in step with its body. If that is not a whole number of bodies,
  it is `X (S X)*` with `X` the part left over, however the body was rotated:
  `"a", any number of ("b", ",", "a"), "b"` is a list of `"a", "b"` by `","`.
- *A terminated or led list grouped by its parts.* Where whole copies of the
  body stand on one side of the repetition and nothing else goes on in step,
  as in `X, S, any number of (X, S)` or `any number of (S, X), S, X`, the
  list may be `(X S)+` as well as `(S X)+`, so every cut of the body is judged
  with the item at either end. `"a", ",", any number of (",", "a", ","), ","`
  and `"a", ",", ",", any number of ("a", ",", ",")` are one language and are
  both refused.

A leading or trailing literal can therefore make the shape a list whose
"items" are that literal; it is judged all the same.

**A run that only fills.** S is not read as a separator where it is one
repetition that may be nothing (`between 0 and N`, `at most N`, `any number
of`, with N at least 2) of one set holding every character X may be, **and the
list can hold at most two items** (`X, optional (S, X)`). A DNS label, `alnum,
optional (between 0 and 61 of (alnum or "-"), alnum)`, is the case: read as a
list of letters parted by runs of letters it would split at every letter, but
nobody can cut a text at something that may be empty and may be the item
itself, and such a text has one reading, since the two items are of a fixed
length and stand at its two ends. With more items that is no longer so:
`digit, any number of (between 0 and 3 of (digit or ","), digit)` reads `0000`
in more than one way, and is refused like its `separated by` form. An optional
mark (a maximum of one), a run that must take a character, and a run that
cannot hold all of X are still separators.

**Why the shape and not the automaton.** Whether a list splits is a question
about a chosen X and S, and the lowered pattern does not record a choice.
`(a,,)+` is one item `a` terminated by `,,`, which splits one way, and also
one item `a,` terminated by `,`, which does not. Each text of either writing
has exactly one parse, so asking the automaton for two parses that cut the
copies of a repetition differently finds nothing. That question is §7.1's. The
check therefore chooses the candidates for X and S from the shape, and asks
the automaton only whether each candidate splits.

**A cheaper question first.** A look-around or a position test only narrows
what matches. The search therefore ignores them all first: a list that splits
one way without them splits one way with them. Only otherwise is the list
searched as written. Without this a list of `host_name`, which begins "not
before 254 name characters", could not be checked within the default budget
(about 4.7 million steps against 2 million; about 22,000 with it), nor could
`http_url_text` (about 21 million; about 62,000).

**Refused though the list meant splits one way.** One text can be two lists:
`X, any number of (S, X), S` is also `any number of (X, S)` read as S between
X. If either reading splits two ways the pattern is refused, and the
diagnostic says it is the other reading that does, naming the item and
separator of the likelier one (the separator being the part that looks most
like punctuation). Writing the list with `separated by` avoids this. Measured
by brute force on small random lists over `a`, `b` and `,`, as the share of
the lists that split one way (and are judged) which are refused:

| Written out as | Refused though it splits one way |
|---|---|
| `X, R of (S, X)` | 0.1% (1 of 1,245) |
| `R of (X, S), X` | 0% (0 of 1,245) |
| `X, S, X, R of (S, X)` | 0% (0 of 568) |
| `X, R of (S, X), S` | 29% (293 of 1,016) |
| `R of (X, S), X, S` | 43% (398 of 922) |
| `S, R of (X, S), X` | 30% (307 of 1,030) |
| `S, X, R of (S, X)` | 43% (405 of 942) |

A refusal whose shortest witness is longer than the brute force writes out (up
to about one case in eleven) is not counted either way.

Text written beside the list adds readings. In a second brute force, of the
2,581 lists that split one way: `"<", X, any number of (S, X), ">"` had 104
refused (4%), the mirrored form 119 (5%), and a literal before the list that is
also the last step of S, such as `" ", X, …` for a separator ending in a
space, 1,388 (54%), mirrored 1,424 (55%). `S, X, any number of (S, X)` had
2,077 (80%) and `any number of (X, S), X, S` 2,097 (81%): both are written
wholly in copies of the body, so every cut is judged.

A third brute force, of 60,005 written-out forms over a smaller stock of parts
in which items and separators collide more often, refused 43% (1,121 of 2,581)
of the one-way lists written with a terminator or a leading separator, and 71%
(1,831 of 2,581) of `X, at least 1 of (S, X), S, X`. It accepted none of the
2,874 that split two ways in any of its forms.

These rates are for these random lists, not for real patterns.

**What has been checked.** A law in the crate's tests
(`separated_forms_law`) takes every pair of one- or two-step X and S over a
stock of ten steps on `a`, `b` and `,`, including separators that may be empty
and runs that could fill an item, writes each list out in the ten groupings
above plus every rotation of the body of the unterminated list, with four
kinds of repetition, and compares with every reading of every text of up to
**six** characters: 447,444 writings, none accepted that splits two ways (the
two accepted shapes above excepted). It says nothing about longer witnesses,
larger stocks, items that may be nothing, items of three steps, or text beside
the list. A second law writes the body **twice**, each repetition any number
of, optional or at least 1, adjacent or with a written round between, over a
stock of eight steps that includes the literals `"a,"` and `";"` and `either
"k;" or "j"`. The brute forces above are random samples with the same limits, and
none found an accepted list that splits. This is evidence, not a proof: the
check chooses candidates by shape, and successive reviews have found shapes
it had missed.

**Not recognized** as that list. Each of these is left to §7.1, or judged as
some other list, so it can split two ways with no error (at most a `-W`
warning):

- a `separated by` list joined to hand-written parts in any other way, such
  as `X, optional (S, (X, repeated, separated by S))`;
- the `optional` around a hand-written list is not counted in its bounds, so
  an item that may be empty can read the empty text as no item or one with no
  error;
- a terminated list, or one with a separator before its first item, whose
  repeated body begins **inside** X or S: with X `"a", ","` and S `","`,
  `"a", ",", ",", "a", any number of (",", ",", "a"), ",", ","` is the refused
  list `("a", ","), repeated, separated by ","` and a terminator, and is
  accepted. No written part says where X ends there. This family is not rare
  among forms written that way: of 8,000 random ones, 436 were accepted, and
  142 of those split two ways;
- the two copies of the item match the same text but are not the same steps:
  `digit, any number of digit` written for `digits` on one side, a literal
  cut differently (`"ab"` beside `"a", "b"`), or an item that differs at all in
  its first or last copy;
- something stands between the item and the repetition, even a step that
  reads nothing (`X, before ";", any number of (S, X)`, or an optional step);
- the repeated body is a choice (`any number of (either (",", X) or
  (";", X))`), or the item is beside the choice that holds the repetition;
- X itself ends in an optional round of S and more of itself, as with X
  `"a", optional (",", "a")` and S `","`, written out as `X, S, X, optional
  (S, X)`. An optional round beside one more copy of it is read as more rounds
  (the canonical form above), so the whole is judged as a list of `"a"` by
  `","`, which splits one way. With `separated by` it is refused;
- the repeated body holds two or more rounds (`X, any number of (S, X, S, X)`),
  or a separator that is only copies of the item (`X, any number of (X, X)`);
- the repetition of the rounds is itself repeated with a minimum above one;
- a list of a fixed length with no repetition (`X, S, X`);
- a list with no item beside the repetition: a terminated list
  (`any number of (X, ";")`), and a **path** with a leading separator
  (`any number of ("/", segment)`), which at most gets
  `SFX-AMBIG-003-W` when a segment may hold `/`. This includes one made of a
  repetition inside another step, and one that only becomes this when its
  `optional` is read together with its rounds:
  `optional (X, any number of (S, X), S)` is `any number of (X, S)`.

**Method.** X and S are lowered to the IR. The list is written out, with its
bounds, as a nondeterministic automaton that marks where each item begins and
ends. Two readers run over the same characters, breadth first: for *cut*, the
list and S alone, started anywhere; for *readings*, the list twice, with
different marks. Look-arounds are exact: a look-behind is a set of states
carried forward, a look-ahead an obligation carried until the text settles it.
When neither X nor S can match the empty text, *readings* implies *cut*, so
the second search runs only when one of them can. With n states in the written
list and m in S, *cut* visits O(n·m) states and *readings* O(n²), each times
the distinct look-around sets met.

**Budgets.** All the lists of one pattern share `max_ambiguity_check_steps`
and `max_ambiguity_check_bytes` (a budget of their own, not what §7.1 left),
which also pay for finding the hand-written ones,
and the written list may have at most 131,072 states. A check that does not
finish is error `SFX-LIM-007`, never silence and never a warning.

## 8. What the compiler reports: `explain`

`safex explain` (and the corresponding Rust API) takes **either** a SafeX
pattern **or** a foreign regex in a declared dialect: `ecmascript`, `python`,
`ruby`, `pcre2` or `rust-regex`. The dialect is required, because the same
regex text means different things in different dialects.

**For a SafeX pattern,** it reports:
- a plain-language reading;
- the scope;
- the captures and their length bounds;
- the cost class and the bound in §9, with every factor named;
- every diagnostic.

**For a foreign regex,** it is a translator and auditor. It reports:
- hidden issues, each with a stable ID:
  - overlapping neighbours, using the same check as §7, applied to the
    regex's own structure;
  - a missing anchor;
  - anchors whose meaning depends on mode or dialect, such as Ruby's `^`/`$`
    or Python's `$` before a final newline;
  - catastrophic structure (nested repeats);
  - shorthands whose meaning differs by dialect, such as `\w`, `\b` and `\d`
    under Unicode;
- a readable SafeX translation where one exists, which is then compiled and
  checked like any SafeX source. A translation is **not** claimed to behave
  the same as the original. `explain` lists every known semantic difference,
  for example leftmost-longest against leftmost-first, or Ruby's `^`/`$`
  against the chosen scope;
- for each unsupported feature, the SafeX primitive that covers its common
  job (§4.9), or a statement that the job is outside SafeX (§10).

A foreign regex can also be **compiled directly**, without translation, by
the regex-dialect front ends of SAFEX21 §7. It then keeps its dialect meaning,
runs on the SafeX VM, which is designed never to backtrack (evidence status:
SAFEX21 §12), and is rejected at
compile time if it uses a construct the VM cannot run safely.

`explain` never executes a foreign regex. Foreign source is compiler input and
diagnostic data only, as SAFEX00 requires.

**No safety verdict for foreign regexes.** The foreign-regex checks are
diagnostics about structure. They are **not** a proof that the regex is safe
on its own backtracking engine, and `explain` must never say "safe" about a
regex running on its original engine. SafeX's resource contract covers only a
`CheckedPattern` running on the SafeX VM, whichever front end produced it,
and only with the evidence status of SAFEX21 §12. Every dialect front end runs under
SAFEX00's source-size, parse-step, nesting-depth and AST budgets, and
`max_ambiguity_check_steps`. A check that runs out of budget is reported as
**not analysed**, never as "no issues".

## 9. Cost and resource contract

All SAFEX00 budgets apply unchanged. v1 adds:

| Budget | Counts | Error |
|---|---|---|
| `max_ambiguity_check_steps` | Work in the §7 product construction, and again for the §7.5 list check | `AmbiguityCheckLimit` (`SFX-LIM-007`) |
| `max_ambiguity_check_bytes` | Bytes the §7 check may keep, and again for the §7.5 list check | `AmbiguityCheckLimit` (`SFX-LIM-007`) |
| `max_determinization_states` | States built for `except` and `all of`, summed over the pattern (`safex-vm` default: 4,096; a list of `C` excluded characters is charged `C + 2`) | `CompileLimit` |
| `max_choice_expansion` | **Cumulative** branches created by `the same NAME`, `optionally wrapped in` and counter expansion, across the whole pattern, including nested uses that multiply. It is charged in advance, before anything is materialized | `CompileLimit` |
| `max_parameter_bytes` | The bytes of each parameter value, checked before instantiation | `InputLimit` |
| `max_counter_value` | The largest count for `the same count of` | `RepetitionLimit` |
| `max_same_text_length` | The compiler-derived maximum length of a `the same text as` capture (§7.3) | `RepetitionLimit` |
| `max_context_chars` | The longest `after`/`before` context (`safex-vm` default: 256 characters) | `RepetitionLimit` |
| `max_nesting_depth_match` | The depth bound of `nested` | `RepetitionLimit` |
| `max_capture_slots`, `max_iteration_steps`, `max_matches`, `max_output_bytes` | As SAFEX00; mandatory once captures, `find all` and `replace` ship | As SAFEX00 |

**The cost class.** For a compiled program of weighted size `P` (SAFEX00's
definition, which includes the expansions above) and input of `N` characters,
one match operation performs at most `P × K × (N + 1)` metered steps. `K` is
the product of the per-construct factors actually used:
- for each `the same text as`, its derived length bound (§7.3), which is at
  most `max_same_text_length`;
- for each `after`/`before`, its derived context length, which is at most
  `max_context_chars`;
- 1 for everything else.

Choice expansion, nesting, counters and the `text up to` scanners are already
in `P`. `explain` prints `P`, `K` and the resulting bound, computed with checked
arithmetic; overflow is a typed `CompileLimit`. The formula is the **modelled**
bound that explains a pattern's cost. The **enforced** guarantee is SAFEX00's
meter: `max_match_steps`, live threads and workspace, never reset per
candidate start. Exceeding the meter is a typed error whether or not the model
predicted it. "Linear" in SafeX always means linear in `N` with these stated
factors, never an unqualified claim.

## 10. What SafeX deliberately leaves out: the 1%

These are rejected with an error that names the construct and the job, and
recommends the right tool:
- Matching whose meaning depends on backtracking order or "never give back".
- General backreferences inside ambiguous structure.
- Unbounded recursion and nesting. These are grammars: use the repository's
  `.tokens`/`.grammar` tools or another parser.
- PCRE control verbs, callouts and embedded code.

Code that genuinely needs one of these uses an ordinary regex or a parser,
explicitly and outside SafeX's guarantees. SafeX does not approximate them
silently (`SFX-P4`).

## 11. Operations (API shape; the Rust API is fixed in a later spec)

Patterns describe text; operations use them. The Rust API exposes at least:

| Operation | Behaviour | Budgets |
|---|---|---|
| `matches` | Boolean, per the pattern's scope | SAFEX00 match work |
| `find` | The match (§6.3) with its captures | + capture slots |
| `find all` | Every non-overlapping match, left to right | + aggregate iteration and match count |
| `replace` | Replaces each match with a template; `"{name}"` inserts a capture and `"{{"` is a literal brace | + output bytes |
| `split` | Splits at each match | + aggregate iteration and output |

Common edits get named operations so that they never need a pattern:
`trim X from the end`, `trim X from the start` and `trim X`.
- X is a character set or a finite set of literals that satisfies
  `SFX-PRIM-004`. A general pattern is rejected: trimming a pattern from the
  end is the quadratic `\s+$` class from §2.
- Each operation is a single scan from the relevant end, charged to SAFEX00's
  match-work budget. Every character is examined at most once.

## 12. Acceptance evidence

Before any v1 construct is called implemented, the evidence must include all
of the following. It follows the SAFEX00 and SAFEX05 style.

1. **Grammar.** `safex.tokens` and `safex.grammar` parse every example in this
   spec. An independent recognizer agrees with them on all token sequences up
   to a stated length, as SAFEX10 does for v0.
2. **Semantics.** An independent reference interpreter, written from the
   formal definitions and not from the engine, agrees with the engine on
   every generated pattern up to a stated size and every input up to a stated
   length, over a small alphabet. Mismatches are zero, and counts are
   asserted in the test.
3. **Ambiguity check.** The checker agrees with a brute-force derivation
   counter on every generated pattern and input up to stated sizes, in both
   directions: no ambiguous pattern is accepted, and no unambiguous pattern is
   rejected within the domain.
4. **Budgets.** Each new budget is tested at its exact boundary and one past
   it.
5. **The 43 alerts.** Each flagged pattern is translated, the translation is
   checked, and its behaviour agrees with the original on the package's
   existing tests plus generated inputs. The only allowed disagreements are
   those `explain` lists as known semantic differences (§8). The `text up to`
   attack string from §4.7 is included. The CodeQL attack strings show
   growth linear in `N`.
6. **Coverage of real regexes.** A separate evaluation spec measures, on a
   public corpus with a checked licence:
   - the share of real patterns that translate into SafeX;
   - for every untranslatable one, the reason;
   - for every lookaround and backreference, which job in §4.9 it does.

   "About 99%" is a target this evaluation must establish. It is not a claim
   of this spec.
7. **Readability.** A comprehension study, regex against SafeX, with consenting
   participants, specified separately. It is not required for implementation
   acceptance, but no readability claim is published without it.

## 13. Implementation order (Rust)

Each step is its own PR, with a spec before code where a step needs detail
beyond this document:

1. The grammar files and parse tests (shared grammar tools only).
2. Lowering to the checked core AST, extending SAFEX00's AST with the v1
   nodes, and the plain-language reading.
3. The ambiguity checker and its brute-force oracle.
4. Engine support for:
   - leftmost-longest search;
   - captures, `find all`, `replace` and `split` (these complete SAFEX00's
     planned qualifications);
   - the §4.9 primitives, one per PR.
5. `explain` for SafeX source, then the foreign-regex auditor and translator,
   one dialect per PR, starting with ECMAScript.
6. Qualification as in §12.
7. **Then** native extensions for Node, Python and Ruby on the same core,
   followed by migration of the repository's flagged call sites and a CI rule
   that, in migrated packages, rejects raw backtracking regexes and SafeX
   source built from non-constant strings.

## 14. Open questions

These are for the owner to decide before the grammar files are written:
- **Keyword spelling.** This spec's phrases (`between M and N of X`, `text up
  to X`, `each line`) are a first proposal. The structure stays fixed, but
  the exact words may change after the owner reviews them.
- **The default `whole word` set.** ASCII (`ascii letter or digit or "_"`) or
  Unicode (`letter or digit or "_"`)?
- **Case folding.** This spec makes `ignoring case` ASCII-only and puts
  Unicode simple folding behind `ignoring case (Unicode)`. Should full folding
  (for example, German "ß" matching "SS") ever be offered?
- **The Unicode version** pinned for v1.
- **The v0 compact notation.** Should it stay a supported front end for
  existing consumers (the Mosaic manifest), or be accepted only as
  `explain` input once its consumer migrates?

## 15. Implementation status: the source front end (`safex-lang`, M4)

`code/grammars/safex/` and `code/packages/rust/safex-lang` implement the source
side of this spec on top of `safex-vm`. Everything below is **tested, not
proved**. No claim is live.

### 15.1 Implemented

- The grammar files (§3), lexed and parsed by the shared grammar toolchain,
  and a typed tree with byte spans.
- The scopes of §4.2 except `each line (Unicode line breaks)`; the positions
  and line breaks; text, with `ignoring case` for ASCII; the named sets, `or`,
  `except` between sets, ranges and `one of`; all of §4.5; `either` in both
  forms; `rest of line`, `rest of text`, `text up to` (both forms, except the
  anchored stop); captures; `after` and `before`; `as a whole word`;
  `optionally wrapped in` without captures; parameters.
- The language's own rules: `SFX-SCOPE-001`, `CAP-001`, `CAP-002`, `SET-001`,
  `BOUND-001`, `PRIM-003` to `PRIM-009`, `PARAM-001` to `PARAM-003`, `OP-001`.
- The split check of separated lists (§7.5), in `safex-lang`.
- The `-W` forms of `AMBIG-001`, `003` and `004`, found by running the VM's
  check a second time with a capture added around every step.
- `explain` for SafeX source. The foreign-regex side of §8 is not here.

### 15.2 Parsed and explained, but refused (`SFX-NYI-001`)

`the same text as`, `nested … at most D deep`, `the same NAME`, `count of`,
`the same count of`, `at least as many`, `a run of the same character`,
`all of:`, `, except` when either side is not a set, `, trimmed`,
`ignoring case (Unicode)`, `each line (Unicode line breaks)`,
`a line starting with`, and a capture inside `optionally wrapped in`.
The `magic_comment` example of §5 uses `trimmed`, so it does not yet compile.
Modules (SAFEX23) are not part of this milestone.

### 15.3 Where the implementation settles or departs from the text above

- **Block `either`** is written as in §5: `either:` and `or:` at the same
  level, each with its own block. The §4.6 production, with `or` inside the
  indented block, is not accepted.
- **Inline branches** cannot use the set operator `or`, which would swallow the
  choice's `or`.
- **Parentheses** group steps: `(digit, "x")`.
- **A suffix** (`as a whole word`, `, except`, `, repeated, separated by`)
  applies to the whole step before it, including its count.
- **`one of`** takes every following comma-separated literal.
- **`text up to X`** without `and including` requires `X` as the next step
  (§4.7). The example `"<", text up to ">"` with nothing after it is refused.
- **Nesting** of blocks, parentheses and prefix words together is at most 32,
  counted on the tokens before the recursive parser runs.
- **Codes not named above** are used: `SFX-LEX-001` to `006` and `007-W`,
  `SFX-SYN-001`, `SFX-NAME-001` to `003`, `SFX-SET-001`, `SFX-BOUND-001`,
  `SFX-PARAM-001` to `003`, `SFX-NYI-001`, `SFX-CAP-003-W` (a captured
  `rest of line` can hold U+2028) and `SFX-LIM-007-W` (the warning check ran
  out of budget). `SFX-AMBIG-002-W` does not exist: overlapping branches are
  always an error.
- **`text up to`** takes at most 256 stops.
- **The `-W` check and look-arounds.** The VM cannot confirm a split that
  needs a window to pass, so where the check cannot finish on a pattern with
  `after`, `before` or `as a whole word`, it is run again with them taken out.
  That only adds readings: a clean answer stands, and a split found is
  reported as one that **may** be there. A split found in one round probed
  alone, where the round holds a position test (an anchor, `rest of` or a
  look-around), is also reported as one that may be there. `SFX-LIM-007-W` is left for budgets
  and the limit of 16 round probes. It concerns harmless splits only; the
  §7.5 check never degrades to a warning.
- **Changed by §7.5.** Lists that used to compile with `SFX-AMBIG-004-W`, or
  with nothing, because no capture could show the difference, are now errors:
  for example `letters, repeated, separated by optional "-"`.
- **`separated by` needs a count that can reach 2** (`SFX-BOUND-001`). With at
  most one item the separator could never be used, and would not be judged.
- **A `one of` list holding a word** is allowed only as the whole of
  `, except one of …` (refused today with `SFX-NYI-001`). Inside a set, with
  `or` or `except`, every member is one character or the source is refused.
- **The Unicode version** of `letter` and its cases is that of the
  `regex-syntax` release the tables were generated from. §14 is still open.
- **`SFX-PRIM-006`** is checked for every `the same text as`, at any depth, on
  the steps up to the compared capture. What cannot be checked is refused:
  a budget running out, or a repetition of something that can itself be split.
- **`explain`** has one budget per file (patterns compiled, shared
  ambiguity-check steps, diagnostics written). What it skips is marked
  `NOT ANALYSED`, never "none found". The same holds for a pattern that waits
  for a parameter it uses, one whose comparisons or warnings could not be
  checked, and every pattern of a file that is refused.

### 15.4 Weakness matrix for the front end

`Modelled` here means argued and tested, not proved (SAFEX21 §12).

| CWE | Where it could occur | How it is addressed | Evidence | Status |
|---|---|---|---|---|
| CWE-674 (recursion) | The shared parser is recursive descent; the tree walks recurse | Nesting measured with a loop and refused above 32 before parsing; a configuration cannot raise it. Needs 256 KiB of stack in release, 2 MiB in debug | Each nesting construct at the limit and one past it, and far past it, on those stacks; fuzzing | Modelled |
| CWE-400/770 (resources) | Source size, token count, expansion by `separated by` and `wrapped` | 64 KiB source (1 MiB ceiling), 16,384 tokens (65,536 ceiling, lexing stops early); every IR node, set range and literal byte charged as it is made, and set arithmetic too; a per-file budget for `explain` | Expansion shapes under a counting allocator, peak below 32 MiB each; large sources in the hostile suite; counted front-end steps bounded by the source size | Modelled |
| CWE-20 (input validation) | Source bytes and parameter values | UTF-8 and lexical checks, a grammar, typed conversion; parameters enter as literal text only | Truncation at every offset, single-byte changes, random words, two seeded generators, a fuzz target | Modelled |
| CWE-1007/176 (bidi, confusables, encoding) | Source that reads differently from what it does | Invisible, format and control characters refused everywhere in source; names are ASCII; mixed-script and look-alike literals warn | Every code point of five Unicode classes, taken from a second source. The confusable test is a heuristic over a few scripts, not UTS #39 | Modelled |
| CWE-1333 (token patterns) | The lexer's regular expressions | Simple token patterns | A structural check in `tests/grammar.rs`, with a negative control | Modelled |


### Replacement-template input admission

A replacement template is a second untrusted input to the language adapter.
Its UTF-8 byte length must not exceed the compiled VM's `max_input_bytes`;
check this before scanning it or allocating parsed parts, even when no match
would use the template. Exceeding it is a typed `InputBytes` runtime error.
The existing `max_template_parts` limit also covers the final literal part.

### Host parameter admission

External parameter maps have independent input bounds: `max_parameters`
(default 256 entries), `max_parameter_name_bytes` (default 64 KiB per key), and
`max_parameter_bytes` (the existing 4 KiB per value). Check map length before
iteration and key byte lengths before lookup or diagnostic construction.
Failures are `SFX-PARAM-004` and `SFX-PARAM-005`, respectively. Check value byte
lengths before linking, cloning, lowering or rendering them; retain
`SFX-PARAM-002` and the declared name's span when available.

Apply these checks to compile, IR lowering, snippet checking, already-parsed
pattern compilation and explanation. Map shape is admitted before module
loading. Explanation returns a typed refusal for a parameter input-budget
failure before building a report. Unknown bounded parameters remain ordinary
file diagnostics. Parameter names in messages use the bounded quoted form;
values are never copied into diagnostics. The admitted map bounds parameter
diagnostic count, and declared-name lookup uses a borrowed ordered index.

## Standalone capability qualification

Both language BUILD files run the capability analyzer before package tests.
Diagnostic code declarations, documentation, ALL order and stable string forms
must be explicit and inspectable rather than emitted through attribute/path
metavariable splices. Preserve every existing diagnostic identifier and span.

Keep the public `print` module path through an explicit re-export of the pure
formatter implementation. This gives the name resolver an explicit module
binding without declaring stdout authority. Formatting output and public paths
stay compatible. Use a descriptive local name for the UpTo inclusion boolean
inside formatting macros so it is not mistaken for a forwarded include macro.
No scanner exemption, stdout grant or dependency scope widening is introduced.

The package scan is local: separately record the dependency-analysis warning
and the reviewed injected interfaces. Repeat formatting/diagnostic round trips,
capability analysis, complete BUILD and lint checks on the changed source before
reviewing and batching this correction into the open language PR.
