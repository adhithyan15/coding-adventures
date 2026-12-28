# SAFEX21: the SafeX VM, its pattern IR, and the front-end contract

## 0. Status and scope

**Status: proposed.** This is a specification, written before
implementation. Nothing in it is implemented yet. It builds on:
- the checked-construction, budget and failure rules of
  [SAFEX00](SAFEX00-checked-pattern-language.md);
- the private v0 Pike VM program, its boolean execution
  ([SAFEX04](SAFEX04-rust-boolean-execution.md)) and its emitted-program
  validator ([SAFEX18](SAFEX18-rust-emitted-program-validation.md)).

This spec makes that engine a **separate, versioned layer**: a pattern IR, a
VM instruction set, and their validators. Any number of front-end languages
can compile to it:
- [SAFEX20](SAFEX20-readable-pattern-language.md), the readable SafeX
  language, is the reference front end;
- [SAFEX23](SAFEX23-snippets-and-modules.md) specifies composition and modules.

§12 states the evidence status of every claim made here. Until that evidence
exists, each guarantee below is a **design requirement**, not an established
fact.

**Order of work (decided 22 December 2026).** The IR, core, VM and the SafeX
front end are finished in Rust first. Node, Python and Ruby then get native
extensions of the same core. A front end written in another language reaches
the core through those extensions (§8).

## 1. Why the engine is separate from the language

People will disagree about syntax. Some will want something Python-like, others
a builder API, and many will want to keep the regexes they already have. None
of that should touch the engine's resource guarantees. So the design separates
two things that regex engines entangle:

| Property | Where it lives | Who can change it |
|---|---|---|
| **Resource safety:** bounded work, bounded memory, typed failure, no backtracking | The core and the VM (this spec) | Nobody. Every front end gets it, and no front end can weaken it |
| **Meaning and readability:** syntax, scope, result-unambiguity, which constructs exist | The front end (SAFEX20 for SafeX), within the policies of §4.2 | Each front end |

A new syntax is then a parser that emits IR, not a new engine.

An existing regex dialect is a front end too:
- constructs on its allowlist compile;
- everything else is **rejected by the front end, the IR validator or the
  core**, before a program exists.

The program validator (§6) is a last line of defence. A rejection there is a
compiler bug (`SFX-INT-001`), never the normal way a construct is refused.

## 2. The pipeline

```text
 front end (any syntax)        core (Rust, shared by all)                      VM
 ----------------------        ---------------------------------------------   -----------
 source --parse--> IR  --->    IR validator -> core checks -> lowering    ---> program
                               (structure,     (budgets,      (expansion,      validator
                                placement,     preconditions, products,        (closed
                                closed node    policies)      instructions)     opcodes,
                                catalog)                                        payloads)
                                                                                   |
                                                                       CheckedPattern -> execution
```

Each stage can reject, with a typed error and a stable ID (§9). Only a
program that passes all of them becomes a `CheckedPattern`. In-process Rust
IR and decoded serialized IR go through **the same** IR validator and core
checks. There is no trusted shortcut.

## 3. The pattern IR

### 3.1 Why a tree IR as well as instructions

Front ends target a **tree IR**, not raw VM instructions:
- the ambiguity check (SAFEX20 §7), the primitive preconditions and the
  plain-language reading all need structure that instructions have lost;
- diagnostics must point back to the front end's source.

The core lowers the IR to instructions. Front ends never emit instructions,
and the core never loads a program from outside itself (§6).

### 3.2 Pattern header

Every IR pattern has a header, set by the front end and checked by the core:

| Field | Values |
|---|---|
| `extent` | `whole-text`, `at-start`, `search`, `each-line(family)` |
| `policies` | The five policies of §4.2 |
| `ir_version` | Integer. An unknown version is rejected |

`extent` is the *only* source of the pattern's scope. The core **lowers it into
the program** as anchors before `Match`, never as a filter
applied to a match afterwards. Post-filtering gives wrong answers under
`leftmost-first`: for example, a whole-text `a|ab` on `"ab"` would find `"a"`
and then fail the end check. The extent is:
- under `each-line`, every line is a **separate VM run** with one candidate
  start, and no instruction consumes or looks past that line's end. That is
  what makes `each-line` a fixed-start extent. All line runs of one call share
  that call's meters and workspace, which are never reset per line;
- SafeX scopes map to it one to one;
- a regex dialect front end sets it from the **API call the host uses**
  (§7.3), not from the pattern text alone.

### 3.3 Closed node catalog

Every node carries an opaque **source span**, used only in diagnostics. The
catalog is closed. A new node kind needs a spec revision with semantics,
budgets, a validator rule and evidence (SAFEX00).

| Node | Payload | Lowering |
|---|---|---|
| `Literal` | A non-empty scalar sequence, plus a case mode (§5.1) | `Char` / `Class` |
| `Empty` | None. Matches the empty string; used for an empty parameter value | Nothing |
| `Set` | Canonical sorted, non-touching scalar ranges | `Class` |
| `Seq` | Ordered children | Concatenation |
| `Choice` | Children | `Split` |
| `Repeat` | Child, `min`, `max` (or unbounded), greedy or lazy | `Split`/`Jmp`, expansion charged to compile budgets |
| `Capture` | Name (or dialect index), child, value modifier | `Save` pairs |
| `Position` | A kind from the closed §5.1 assertion set | `Assert` |
| `ScanUpTo` | A literal set satisfying SAFEX20 `SFX-PRIM-004`, anchoring, include flag | `Scan`, then the literal set if included |
| `Context` | Direction, polarity, child (maximum length derived by the core) | `Look` |
| `SameChoice` | A capture name over a finite set | Expanded into branches |
| `SameCount` | A capture name, the counted child, the relation (equal, or at least) | Expanded into branches |
| `SameText` | A capture name | `EqualText` |
| `RunSame` | A minimum length | `SamePrev` loop |
| `Nested` | Open, close, depth bound, inner child | Expanded to the depth bound |
| `Intersect` | Children that must all account for the same span | Product construction, under `max_determinization_states` |
| `Except` | A child and the excluded child | Difference construction, under `max_determinization_states` |
| `Param` | A parameter name | Replaced by `Literal` or `Empty` at instantiation (SAFEX20 §4.10) |

The IR has no backreference, recursion, atomic, possessive, conditional or
code node. A front end that meets one of those either maps its *job* to a
node above or rejects it.

### 3.4 Placement rules

The IR validator enforces where each node may appear. These rules hold under
every policy:

| Inside | Allowed | Forbidden |
|---|---|---|
| `Context`, `Intersect` and `Except` children | `Literal`, `Empty`, `Set`, `Seq`, `Choice`, greedy `Repeat`, `Position` | Everything else, including captures, equality nodes, `ScanUpTo`, `Nested`, `Param`, lazy `Repeat`, and a nested `Context`, `Intersect` or `Except` (`SFX-IR-003`) |
| Any repetition that can match more than once: a `Repeat` with `max` above 1, `Nested`, and the counted child of `SameCount` | Anything except as below | A `Capture` that `SameText`, `SameChoice` or `SameCount` refers to, whatever the `captures_in_repetition` policy (`SFX-IR-004`) |
| Anywhere | `SameText`, `SameChoice`, `SameCount` | A reference to a capture that is undefined, defined later, inside a `Context`, inside a repetition, or not present on every path that reaches the reference (`SFX-IR-005`) |
| A finished `CheckedPattern` | — | Any unresolved `Param` (`SFX-IR-006`) |

The raw-value rule (SAFEX20 `SFX-PRIM-007`) applies to every capture that
`SameText`, `SameChoice` or `SameCount` refers to.

### 3.5 Interchange form

The IR has a canonical, versioned binary form, so a front end written in
Python, TypeScript, Ruby or any other language can hand a pattern to the Rust
core through a native extension. The core treats it as **untrusted input**:
- it decodes under SAFEX00's source-size, parse-step, AST-node and nesting
  budgets, iteratively, never by recursion on input depth;
- it checks every length prefix against the remaining bytes and the budgets
  **before** allocating anything;
- it rejects:
  - unknown versions, unknown tags, trailing bytes and non-canonical
    encodings;
  - surrogate code points and scalars above U+10FFFF;
  - unsorted or touching ranges;
  - duplicate capture names, and names over the name budget;
- it renders any decoded name or span in diagnostics only under the escaping
  rules of SAFEX20 §3;
- it then runs every check in §3.4 and §4, exactly as for in-process IR.

## 4. The core

### 4.1 Checks every front end gets, and cannot turn off

- the SAFEX00 budgets, and the v1 budgets of SAFEX20 §9 and SAFEX23 §9;
- the ambiguity check's two budgets, `max_ambiguity_check_steps` (work) and
  `max_ambiguity_check_bytes` (memory the check keeps, charged before it is
  allocated). Running out of either is "not analysed", never "unambiguous";
- the placement rules of §3.4;
- the preconditions of every non-regular or windowed node:
  - `SameText`: SAFEX20 §7.3 in full. That means a derived length bound,
    derivation-level unambiguity before the capture, a fixed extent, a
    capture present on every path, the raw-value rule and the fail-closed
    approximation;
  - `ScanUpTo`: `SFX-PRIM-004`;
  - `Context`: a derived maximum length within `max_context_chars`;
- for any pattern containing `SameText`, the core runs the SAFEX20 §7
  ambiguity check **as `reject`, whatever the `ambiguity` policy**. A check
  that runs out of budget rejects the pattern;
- cumulative expansion accounting, charged before anything is materialized;
- capture-slot limits.

For a pattern with `SameText`, the derivation check and the search that
follows it draw on **one** pair of those budgets.

### 4.2 Policies a front end declares

| Policy | Values | SafeX (SAFEX20) | Regex dialect front ends |
|---|---|---|---|
| `match_policy` | `leftmost-longest`, `leftmost-first` | `leftmost-longest` | `leftmost-first` |
| `ambiguity` | `reject`, `report` | `reject` | `report` |
| `scope` | `required`, `api` | `required` | `api` (from the host call, §7.3) |
| `captures_in_repetition` | `forbid`, `last-iteration`, `reset-per-iteration` | `forbid` | Per dialect (§7.2) |
| `lazy_repetition` | `forbid`, `allow` | `forbid` | `allow` |

**Every value keeps the work bound.** Leftmost-first priority, lazy
repetition and capture bookkeeping are standard on a Pike VM and linear in the
input, as RE2 shows. Policies decide what a pattern *means*. Correct results
also depend on the placement rules (§3.4) and the execution rules (§5).

The core rejects inconsistent combinations (`SFX-IR-007`):
- a lazy `Repeat` needs `leftmost-first` and `lazy_repetition: allow`;
- `leftmost-longest` needs `ambiguity: reject` whenever the pattern has
  captures. Under longest-match, ambiguous submatches have no single defined
  answer.

**When `leftmost-first` may be used.** Only by a front end whose source
language already gives order a meaning:
- a lexer front end compiling an ordered token table (`.tokens`), where an
  earlier rule takes priority over a later one;
- a regex dialect front end (§7).

SafeX source (SAFEX20) never selects it. It requires `ambiguity: report`
(`SFX-IR-007` otherwise), because the check has nothing to reject: the result
is defined by priority. The compiled pattern records
`AmbiguityAnalysis::NotApplicable`, which is not a claim of unambiguity.

**What it means exactly.** Among matches at the leftmost start, the one found
on the highest-priority path: the earlier branch of a `Choice`, and for a
greedy `Repeat`, one more round before leaving. A round that matches nothing
leaves an unbounded repetition with the priority of the branch it took. This
is what the `rust-regex` dialect does, and `safex-vm` lays such loops out as
that crate does: `x*` over a nullable `x` as `(x+)?`, and `x{n,}` with `n > 0`
looping on its last required copy. Backtracking engines differ among
themselves on empty rounds; a front end for one of them must state the
difference. Lazy repetition is not implemented (`SFX-M1-001`).

The policies are recorded on the `CheckedPattern`, and `explain` prints them.
A consumer or a CI rule can then require SafeX policies rather than a
dialect's.

### 4.3 Allowed operations

Each `CheckedPattern` records the set of operations it permits.
- The fixed-start extents are `whole-text`, `at-start` and `each-line`. A
  pattern with `SameText` must have one of them; a `search` extent is rejected
  at compile time (SAFEX20 `SFX-PRIM-003`).
- Such a pattern permits only single-start operations, `matches` and `find`.
  The allowed-operations set records this, and `find all`, `split` and
  `replace` are refused when called.
- The API checks this set on every call. Any other operation gets a typed
  error (`SFX-OP-001`) and never runs.

### 4.4 Input generation (`safex_vm::generate`)

The core can also work out inputs from a checked pattern. The API describes
**what a pattern does**, for authors, migrations and evaluations. It is not
evidence about the engine: every text it reports is judged by the same program
the VM runs, so a text the program wrongly refuses is silently dropped. Engine
tests therefore derive structured inputs from the tree with separate code.

| Call | Returns | Guarantee |
|---|---|---|
| `Generator::examples` | For each choice branch, loop count (`min`, `min + 1`, a near `max`), set edge, stop and nesting depth, a text whose derivation takes it; optionally random derivations from a caller's `Rng` | Each text is accepted by `matches`. Targets no attempt satisfied are listed as **uncovered**, which does not prove that no text exists |
| `Generator::near_misses` | Texts one deletion, replacement or insertion from an example | Each is refused by `matches` |
| `compare(a, b)` | A shortest text `a` accepts and `b` refuses, and the reverse, and the coverage | Both witnesses are run through both patterns. `Complete` means every text of every length was decided; `UpToLength(n)` means only those of at most `n` characters |
| `Generator::worst_case` | The costliest text **found** for `find` or `find_all` | The steps are the VM's own meter. It is not a proof that no costlier text exists |

`compare` compares membership only, not spans or captures. When neither
program has `Scan`, `Look` or `EqualText` it is a breadth-first product of the
two programs' thread sets, so it can finish for all lengths. Otherwise it
tries every text, shortest first, over one representative of each character
class (several, for equality), which reaches only short lengths.

**What `covers` claims.** A text the VM accepts may be accepted by another
branch than the one it was derived through. A target is credited only when the
derivation made that decision and every position test, window, first stop and
the extent hold in the finished text. An accepted text that fails this is kept
with nothing credited, and the target is listed as uncovered.

**Limits.** Every call has its own finite budgets (`GenerationLimits`:
candidates, result count, text bytes, derivation and product work, VM steps,
product-state and character-class bytes, compared length). A spent budget is a
typed `GenerateError`; `compare` reports with it the length up to which it had
found nothing, or returns the witnesses it has with `UpToLength`. In the same
way `near_misses` returns the misses it has with `stopped` set. Reaching
`max_results` sets `truncated` and is not an error. Every VM run is held to the
steps the call has left, and counts as a candidate. The one exception:
`compare` confirms its witnesses under a second allowance of the same size, so
one call can spend up to **twice** `max_work` and `max_vm_steps`. No call
recurses on pattern depth.

`Coverage::Complete` speaks about the two pattern languages. It ignores runtime
limits such as `max_input_bytes`.

**Status: modelled.** Tests ran (§12); nothing is proved. Not built: a
`compare` over finite states for stops and windows, byte-oriented inputs, and
the FSE18 ReDoS strings.

## 5. The VM

### 5.1 Instruction set, version 1

v1 keeps SAFEX18's v0 opcodes, extends `Assert`, and adds five opcodes.

| Opcode | Behaviour | Weight in `P` | Factor in `K` |
|---|---|---|---|
| `Char`, `Any`, `Class` | Consume one scalar that matches | 1, plus 1 per range of the class | 1 |
| `Assert` | Zero-width test of one kind from the closed set below | 1, plus the ranges of its word-set table | 1 |
| `Save` | Record a capture position | 1, plus the capture slots copied | 1 |
| `Split`, `Jmp` | Control flow. `Split` targets are ordered by priority | 1 | 1 |
| `Match` | Accept | 1 | 1 |
| **`Scan`** | Zero-width if an occurrence of its literal set begins here; otherwise consume one scalar and stay at this instruction (§5.3) | Its automaton's worst-case step cost, plus its size | 1 |
| **`Look`** | Zero-width test of a window of at most `L` scalars before or after the position (§5.3) | Its sub-automaton's worst-case step cost, plus its size | `L` (the window is evaluated once per position, at most `L` steps) |
| **`EqualText`** | Consume exactly the text recorded between a `Save` pair, compared scalar by scalar | 1 | The derived length bound |
| **`Switch`** | Consume one scalar and go where its table sends that scalar; with no entry, the thread dies | 1, plus the bits of the table's length (a binary search) | 1 |
| **`SamePrev`** | Consume one scalar equal to the one just before the position. Fails at offset 0, and at the start of a line under `each-line` | 1 | 1 |

**The class charge is by size, not by work.** A `Class` is charged 1 plus its
number of ranges before the character is tested, hit or miss. The test itself
is one bit of a 128-bit map for an ASCII character and a binary search of the
sorted ranges otherwise, so the charge is an upper bound on the compares, and
steps do not depend on how the test is done.

**A yes/no answer records no captures.** An `is_match` search stops at its
first match and returns none of it, so its `Save`s record nothing and no
thread carries a capture vector. A `Save` is still charged its weight, so
steps, and every bound on them, are those of the search that records. A
program holding `EqualText` reads its captures, so its yes/no searches record
them as any other search does. (`safex-vm/src/vm.rs`: tests compare spans and
steps with and without recording, compare `is_match` with `find` on generated
patterns with captures, and check that a comparison still matches under
`is_match`.)

**Keyword tries.** The core may lower the literal branches of one choice as a
trie that shares their prefixes, using `Switch`, `Char`, `Split` and `Jmp`.
Literals save nothing, so texts and captures are unchanged; thread order within
one start only chooses between captures, of which an accepted pattern never has
two. The ambiguity check reads the unshared program, and the shared program is
never longer than it. Without this, a search over a list of `k` words costs
about `2k` steps at every position.
That argument is for `leftmost-longest`; under `leftmost-first` only choices
whose order cannot matter are shared ("Keyword tries under `leftmost-first`",
below).

**The closed assertion set:**
- `start-of-text`, `end-of-text`;
- `start-of-line(family)`, `end-of-line(family)`;
- `word-boundary(table)`, `not-word-boundary(table)`;
- `end-before-final-newline(family)`, for Python's and PCRE2's `$`.

The line families are a closed enum:
- `safex`: CR LF, LF, CR. The point between CR and LF is neither;
- `safex-unicode`: `safex` plus U+0085, U+2028 and U+2029;
- `lf`;
- `ecmascript`: LF, CR, U+2028 and U+2029, each on its own.

A word-set table is a canonical set of ranges.

**In `safex-vm` (M3)** the word boundary has no table: the word set is fixed to
the ASCII set `0-9 A-Z _ a-z`. Every other character, including every letter
outside ASCII, is not a word character, and neither is the edge of the text.
`\b` holds where exactly one of the two neighbours is a word character. It is
equivalent to a one-character look behind and ahead; it is a single assertion,
charged 5 (one plus the four ranges). Declared word sets
(`where word characters are SET`) and Unicode word sets are not implemented,
so a `.tokens` grammar that relies on a Unicode `\b` cannot be expressed yet.

**Case modes** for `Literal` are a closed enum: `exact`, `ascii-fold`, and
`unicode-simple-fold(version)`. A dialect whose case rule is none of these
must reject the case-insensitive construct.

There are no counter registers. Counted primitives are expanded.

`explain` reports `K` using the **derived** length bound of each `SameText`.
`max_same_text_length` is the ceiling that bound must not exceed.

### 5.2 Execution

The VM is a Pike VM, as in SAFEX04. Threads advance in lockstep over the
input. Work and live state are charged to SAFEX00's meters, which are never
reset per candidate start.

**Deduplication.** At each position the VM keeps at most one thread per
instruction. Which thread survives depends on the policy:
- **`leftmost-first`:** the thread with the earliest start wins, and among
  those, the higher `Split` priority. When a thread matches, every
  **lower**-priority thread is discarded, and the higher-priority threads
  keep running. The result is the last match recorded before no thread is
  left. This is RE2's rule: `a+` on `"aaa"` gives `"aaa"`.
- **`leftmost-longest`:** the thread with the earliest start wins. The VM
  records the accepting position with the earliest start and, among those,
  the greatest end. A match from a later start never ends the search while a
  thread from an earlier start is alive. The search ends when no thread from
  the recorded start or earlier remains.

Each rule is a single pass with at most one thread per instruction at each
position. Work therefore stays within the `P × K × (N + 1)` model of SAFEX20
§9, where `K` comes from `EqualText` and `Look` (one factor per construct, as
stated there). Window work is charged to the match-step meter like any other
VM work.

**Start skip (modelled; tested by differential runs).** In an unanchored
search, when no thread is alive and no match is recorded, the VM may pass over
the positions where no match can begin, without executing them. It does so
only for a program whose start closure (the instructions reached from
instruction 0 without consuming) holds nothing but `Jmp`, `Split`, `Save`,
`Char`, `Class` and `Switch`. A program whose start closure holds `Match`,
`Assert`, `Look`, `Scan` or `EqualText` is never skipped, and neither is any
extent but `search`.

A position is passed over only if its character is one that no waiting
instruction of the start closure accepts. The VM tests a superset of those
characters (the first bytes of their UTF-8 forms), so it may stop at a position
that turns out not to begin a match; it never passes one that does.

**Each position passed over is charged exactly what executing it would have
cost:** `q` match steps and one decode step, where `q` is the summed weight of
the start closure's instructions. `q` is at most `P`. The skip never charges
past a limit: it passes over at most
`min((step limit - steps) / q, decode limit - decode steps)` characters and
reads no more bytes than that before it is charged; the VM then goes on one
position at a time, so a budget error is raised by the same charge as without
the skip. A call's answer, its `Usage` (steps, decode steps, peak threads,
workspace and memo bytes) and any error are the same with and without the
skip. The `P × K × (N + 1)` model is unchanged: skipped positions are counted
in `N`.

The skip is not taken at a step where some thread read the character and went
on, while the memo of dead states may hold a mark at or after the position (a
dead state is dropped without charge, so the cost there is not `q`), when the
start closure's threads would exceed `max_live_threads`, while a trace is
recorded, or when a budget cannot pay for one position. A checked pattern can
also be told not to skip (`without_start_skip`), and says whether it may
(`has_start_skip`).

This is not the literal-prefix prefilter of other engines. A prefix skip passes
positions where a thread would have advanced, whose cost is not a constant, so
it cannot be charged exactly.

**The scan behind the skip.** Looking for the next byte of the set is one
interface, `StartScan`: given the text, an offset, a limit on the bytes to
pass and the set of lead bytes, it answers where to resume and how many
characters lie between. The built-in implementation is safe
code (fixed-size chunk loops the compiler can vectorise, checked against the
exact set), so `safex-vm` keeps `forbid(unsafe_code)` and needs no dependency
and no host authority. An application may inject another one.

**Scanner work is not metered. It is bounded by the bytes handed over.** The
text given to any scanner ends at the last character boundary at or below the
offset plus the limit (and no later than the search's window), so that even a
scanner that reads everything it is given reads no more than the budget can
still pay for.

That alone bounds one call, and a scanner may stop early, so it is asked again
at the next position. So an **injected** scanner is also handed a **growing
window**: at most `w` bytes past the offset, `w` starting at 64 in each call of
the VM. After an answer that lands at the end of what was handed, `w` doubles;
after any other, `w` becomes the larger of 64 and twice the bytes passed. A
short window is only an early stop, so nothing observable changes. What is
handed past the offset, summed over a call, is then at most a constant times
the positions run and the bytes passed, both of which the budgets meter; over
one search of a text of `N` bytes it is `O(N)`. The built-in scan is handed the
whole of the budget's cut: it reads at most one 32-byte chunk past where it
stops.

**An injected scanner is handed only the bytes from the offset to the cut**,
with 0 as its offset, and the VM adds the offset back to the landing (a sum
that does not fit is rejected like any other bad landing). It has nothing
before the offset to read, so the total above covers everything it can read.
It needs nothing from there: a program whose start closure holds a test that
looks back (`Assert`, `Look`) has no skip, so no scanner is asked. The contract
below still holds for any offset, which the conformance suite tries.

The contract of an implementation:
- the landing is at or after the offset, at most the limit beyond it, not past
  the text, and a character boundary;
- it is **never past** the first character whose lead byte is in the set. It
  may stop early, which only costs time; it may not stop late;
- the count is exactly the characters between the offset and the landing.

What the VM checks, by the way the scanner was injected:

| A broken scanner that… | `with_start_scan` (checked) | `with_trusted_start_scan` |
|---|---|---|
| answers outside the limit, or inside a character | rejected | rejected |
| miscounts | rejected: the VM counts again | rejected: the VM counts again |
| lands late, past a possible match | rejected: the VM reads the passed bytes | **not detected: answers can be wrong** |

A rejected answer is dropped and the rest of the call walks, so it costs time
and changes nothing. Whatever an injected scanner answers, the VM never passes
or charges more than the budget pays for. A panic in one is not caught.

The check that nothing was passed reads the passed bytes again, so a checked
scanner is no faster than the built-in one; it is for testing an
implementation. Speed needs the trusted route, where one clause, "never past",
rests on the implementation. Evidence for it is the conformance suite
(`safex_vm::conformance::check_start_scan`, which any implementation can run)
and, for `unsafe` code, Miri and a security review.

**Two configurations are reported, and each figure says which it is.** (1) No
`unsafe` anywhere: the built-in scan. This is SafeX as specified. (2) An
optional SIMD backend using `unsafe` behind this interface, injected by the
application through the trusted route. It would be a separate crate and is not
built.

**Iteration (modelled).** Under `leftmost-longest`, `find all`, `split` and
`replace` may read past a match in search of a longer one, and repeating that
for every match is quadratic in `N`. The VM therefore remembers failures
(Reps, "Maximal-munch tokenization in linear time", TOPLAS 1998):
- **Dead states.** If a search reports `[s, e)`, no state (instruction,
  offset) that it visited at an offset greater than `e` can reach `Match`: it
  starts no thread after its first match and drops threads that start later, so
  such a match would have begun at or before `s` and ended after `e`, and
  would have been reported instead. Later searches drop any thread entering a
  recorded dead state. Results and captures do not change.
- **Cost.** Each (instruction, offset) is then visited at most three times in
  one call, so a whole iteration is modelled at `3 × P × (N + 1)` match steps,
  and at most `(P + 2) × (N + 1)` decode steps (searches at different points of
  a repeated word record different states, so up to `P` of them may read one
  stretch).
- **Memory.** The marks are charged, before they are made, to what one
  search's workspace leaves of `max_vm_workspace_bytes`; marks behind the
  current search are dropped. A mark that does not fit is not recorded. The
  bounds above then no longer hold, the older `P × (N + 1)²` does, and
  `max_iteration_steps` still ends the call with a typed error.
- **Decode budget on large inputs.** `(P + 2) × (N + 1)` can exceed the
  default `max_decode_steps` (8,388,608) for a large program over a large
  input. That is a typed `DecodeSteps` error, never a wrong or partial answer.
  A `replace` also charges one step per template part per match to the same
  `max_iteration_steps` meter the searches draw on.
- **Under `leftmost-first`** the same memo is used. A match discards only
  threads of lower priority than the one that made it, and the result `[s, e)`
  is the last match recorded, so every thread alive past `e` was followed
  until it died without reaching `Match`. Its states are therefore dead for
  later searches. This is an argument, not a proof; tests compare results with
  the memo on and off, with a broken memo as the control.
- **The gate.** A mark says something about an (instruction, offset) pair
  alone, so it is sound only while no instruction reads a thread's history.
  `safex-vm` decides this with an exhaustive match over its opcodes: a program
  holding any history-dependent opcode (`EqualText`), or too
  many instructions for a 32-bit program counter, runs with **no** memo and
  keeps the `P × (N + 1)²` bound under `max_iteration_steps`.
- **Scope.** This has tests and no proof (§12).

**Workspace admission (modelled).** The bytes one search needs depend only on
the program. `compile` computes them and refuses a program that no call could
run (`SFX-LIM-006`, the SAFEX00 workspace limit); every call checks the same
number again before it allocates, and takes the memo's room from what is left.
The memo's queue is charged for its capacity, not its length.

The workspace formula is over **fixed sizes**, written as constants: 32 bytes
a thread, 16 a closure stack entry or `EqualText` state, 24 a kept state
entry, 8 a word or a `Scan` bit word, and 48 a scanner. They are what the
`safex-vm` structures measure on a 64-bit target, but they are not read from
the build, so `Usage.workspace_bytes`, and which patterns `compile` admits
against the workspace limit, do not move when a layout changes, and are the
same on every target. That claim is about the workspace limit only:
`max_program_bytes` and the memo's prices still follow `size_of`, so what they
admit, and `Usage.memo_bytes`, can differ between builds. On every target a
compile-time check keeps each structure within its constant, and on 64-bit
targets a test compares the two; a structure that grows past its constant must
raise it, as a deliberate change.

**Keyword tries under `leftmost-first`.** There the order of the branches is
the result (`ab|a` on `ab` is `ab`; `a|ab` is `a`), and a trie tries a shorter
word first and moves the literal branches ahead of the others. So under
`leftmost-first` a choice is shared only when its order cannot matter: every
branch is a literal and no word is a prefix of another. Two words that both
match where a thread enters the choice are both prefixes of the text after
it, so one is a prefix of the other; without that, at most one word matches
at any position and only one thread leaves the choice, in either program.
Two threads at one trie instruction and position have read the same prefix
from the same entry, so they had already merged at the choice's first
instruction, in both programs. Other choices are lowered branch by branch, as
written. This is an argument, not a proof; tests compare the shared and
unshared programs and the exhaustive oracle under `leftmost-first`, with a
trie that ignores the rule as the control (`safex-vm/src/trie_tests.rs`).
(Before this, no choice was shared under `leftmost-first`, which the regex
front end always uses: `Sherlock|Holmes|Watson|Irene|Adler` cost two steps a
keyword at every position.)

**Keyword tries.** Building them is priced before lowering, per word and per
byte, against `max_compile_steps` (`SFX-LIM-004`).

**Singleton sequence views for keyword literals.** A separate compiler slice
may recognize a choice arm consisting only of one or more `Seq([child])`
wrappers ending at a nonempty exact `Literal`. It borrows that literal; it does
not rewrite public IR, concatenate multiple children or erase original nodes or
source spans. Capture, assertion/context/window, repeat, empty sequence,
multi-child sequence, class and other node kinds stay opaque. Original empty
Literal nodes are malformed and cannot be rescued by this view. The existing
leftmost-first all-literal/no-prefix gate and reverse-window exclusion remain.

Original header, tree, no-shared-subtree, depth, node, policy, unshared size,
compile-work and program-byte validation runs first. In particular, a smaller
optimized program cannot admit an original over-depth, malformed or oversized
arena. The checker still uses `Sharing::Off` and its original `Layout` for
ambiguity sites and diagnostics. Explicit Off compilation requests a direct
literal view and preserves its original pricing and program. A normal shared
compilation may select a private prepaid singleton view after those checks.
No public capability, frontend rewrite, new executor or SIMD mode is introduced.

The same deterministic borrowed view must feed the three former partition
gates: construction pricing, shared sizing and emission. Emission may use an
expanded view only for a trie already selected by sizing; other branches emit
the original children. Off/check lowering never follows singleton wrappers.
The helper is iterative, uses checked indices and has an original-node-count
walk cap. No new recognition map or persistent cache is retained.

The additional logical compile price is explicit and conservative. Let `B` be
the original IR validator's compile-work subtotal (lowering work `W`,
direct-literal trie construction `Told` and scan construction). This subtotal
does not promise that every later program-validation, ambiguity or workspace
admission stage fits at exactly `B`; all those independent checks remain. Exact
constructor minima are claimed only where constructor boundary tests cover
them. If no Choice has an immediate
singleton-Seq arm, keep direct recognition and its original price exactly.
Otherwise, with `N` original nodes, reserve `A = 4*N` units before two
allocation-free administrative passes over the arena and its tree edges.
After original admission, the first pass reuses the exhausted original depth
buffer for `probe_depth`: a singleton Seq has checked `1 + probe_depth(child)`;
every other node, including Literal and opaque terminals, has value 1. Children
precede parents in the validated arena, so this counts exactly the production
view helper's node visits through Seq wrappers to a Literal or opaque terminal.
The original full depth checks have already completed and are never replaced
by these probe bounds. In the same pass, compute `r(choice)` as the sum of
`probe_depth(arm)` for its immediate singleton-Seq arms and zero elsewhere. Let
`R` sum those local bounds. Compute each Seq's child `E` and probe depth in one
child-edge visit, and each Choice's child `E` and local `r` in one arm fold:
there is no additional edge walk hidden in `A`. Propagate `E` through the
original tree: Seq/Choice sum their children's
values plus local `r`; Capture/Context forward their child's value; Repeat
multiplies by its maximum copy count, or `min+1` when unbounded; other leaves
are zero. The completed original work buffer is reused for this propagation;
no extra vector, persistent cache or administrative pass is introduced.

Require `B + A + 2*R + E <= max_compile_steps` before any new wrapper follow.
The second pass walks the allocation-free view, counts words and bytes and
computes `Tnew` with the existing construction-cost formula. Direct words are
retained, so `Tnew >= Told`; checked subtraction gives `delta = Tnew - Told`,
never a refund of an original charge. Require
`B + A + 2*R + E + delta <= max_compile_steps` before allocating any expanded
word/other vector, sort or trie. The two `R` payments cover the estimator and
one shared sizing pass; `E` covers copied emission views. Every arithmetic
operation is checked; overflow or excess is global `SFX-LIM-004` with no source
span before lowering. An opaque singleton arm may still incur conservative
probe cost. Newly probed shapes can therefore have stricter near-limit compile
admission; this is not transparent resource equivalence. Direct-only legacy
pricing stays unchanged.

For the seven-node grouped `a|b` shape with two singleton arm wrappers and two
outer singleton wrappers, `B=9`, `A=28`, `R=4`, `E=4`, `delta=8`: the price is
57, with 56 refused. The direct three-node choice keeps its old price 13;
explicit Off compilation retains the grouped legacy price. These are logical
model units, not CPU instruction counts or elapsed-time bounds. Probe chains
stop at opaque nodes: deep content below a Repeat, Choice, Capture, Context or
multi-child Seq does not increase that terminal's probe depth. In the existing
million-level Seq/Choice/Repeat(1,1) stack fixture, `N=1,000,001`,
`B=1,333,335`, `R=E=666,666` and `delta=0`, giving price `7,333,337`, which fits
its original ten-million compile allowance. The previous full-subtree-depth
bound needlessly refused that cheap-to-probe tree; its failed qualification
and diagnostic maximal-budget fixture are retained as superseded evidence.

Additional retained compiler storage is one private view-mode value in
`Validated`; borrowed views and price counters are constant-size values.
Original IR, public source ranges and the frozen runtime workspace header stay
unchanged. Original ambiguity/policy analysis remains mandatory and never reads
the optimized program as a substitute for its original unshared Layout. A
resulting `CheckedPattern` is returned only after that analysis and all ordinary
checks succeed, following the existing constructor ordering.

Runtime Usage is charged against the actual validated program, as for existing
trie sharing, and may differ when Switch replaces branches. Workspace is still
recomputed and compared before allocation; live threads, ordered work/decode,
end/Match and result limits remain active with typed failures. No receipt
specialization, cache, decoder/length shortcut or host authority belongs here.

Acceptance extends the existing shared/unshared/oracle comparisons across
operations, policies and extents with wrapped arms, prefixes/duplicates,
Unicode/NUL, source spans/captures, opaque nodes, original malformed/depth/node
refusals and exact/one-under compile prices. Owned work-omission, wrong-order
and cross-Capture controls must expose broken decisions. Keep linked-snippet
safety regressions and affected frontend checks. Source, coverage and native
artifacts require separate qualification; opcode or Usage reductions establish
no native speedup or release acceptance.

**What makes deduplication exact.** Merging two threads is correct if their
futures are identical, or if neither has one. A thread's future depends on
its instruction, the position and, inside an `EqualText`, how far it has
compared and what was captured. §5.3 is designed to ensure its history does
not matter for `Scan` and `Look`.

For `EqualText` the captures are **not** part of the key. A thread is keyed
by its instruction and, at an `EqualText`, its progress, so there are at most
`K` states for that instruction and one for every other. The argument rests
on the check of SAFEX20 §7.3 item 5, that the pattern with each comparison
replaced by a copy of the captured sub-pattern gives no text two results:

> Let two threads be in one state with different captures, and let `A` still
> be able to match. In the copy pattern the other thread, `B`, has read the
> same text and is at the same place (inside a comparison it may follow `A`'s
> path through the copy, which read the same characters). `B` followed by
> `A`'s ending is then a second result for that text. So neither can match,
> and it does not matter which is kept.

Keying by captures instead is unsound for the work bound: threads that can no
longer match (behind a later `start of text`, say) are not merged, their
captures differ, and their number grows with the input. An implementation of
this spec did that and exceeded `P x (N + 1)`. This is an argument, not a
proof. The step bound does not depend on it; the results do.

Merging mid-comparison only ever involves threads that were already merged at
entry: two threads at one `EqualText` with the same progress have read the
same characters since they entered it, so they entered at the same position,
where they shared one state.

A program holding `EqualText` is searched from one start (per line under
`each line`) and never uses the memo.

### 5.3 Windows: how `Scan` and `Look` see past the position

**Why the earlier design failed.** An earlier draft shared one `Scan`
automaton across threads, and a review showed this is unsound. Search
`"aabzaby"` for `"a", text up to and including "ab", "y"`:
- a thread that started scanning at offset 1, and a thread entering the scan
  at offset 2, both reach the `Scan` instruction at offset 2;
- their futures differ, because an occurrence can straddle the later thread's
  entry point;
- deduplication kept the wrong thread, and the correct match [1,7) was lost.

**The v1 design.** Every windowed test is a function of the position alone:
- **Lookahead window.** The VM reads `W` scalars ahead, where `W` is the
  longest literal of any `Scan`, or the longest forward `Look`, in the
  program. For each `Scan` and forward `Look`, it decides once per position
  whether the test holds **at that position**.
  - For a `Scan`, the test is whether an occurrence of its literal set
    begins there.
  - The `Scan` automaton is a multi-literal DFA with a full transition table
    (Aho–Corasick with failure links compiled out), so each input step costs a
    constant, already counted in its weight. It reports occurrences where they
    end, so the VM runs it `W` positions ahead and marks where each occurrence
    begins.
  - A forward `Look` is decided at each position by running its
    sub-automaton over at most `L` scalars of the window: at most `L` steps,
    which is its `K` factor.
- **Lookbehind window.** The VM keeps the last `L` scalars for backward
  `Look`.
- **`Scan` threads.** A `Scan` thread at a position where an occurrence
  begins continues, zero-width, to the next instruction. Anywhere else it
  consumes one scalar and stays at the `Scan`.
- **`include`.** It is lowered as a `Scan` followed by the literal set
  itself. `SFX-PRIM-004` ensures exactly one member can match there.
- **Lines.** Under `each-line`, windows never cross a line break.
- **Context for positions.** A `Position` inside a `Look`, or an anchor at
  either end of a `Scan` literal, can need one scalar beyond the window, so
  both windows hold one extra scalar.
- **Cost.** Let `L_back` be the longest backward `Look`. The windows are
  charged to workspace under `max_vm_workspace_bytes`: `W + L_back + 2` scalars,
  plus the per-position flags inside the forward window. Each `Scan` DFA's
  table (states × character classes) is charged to `max_determinization_states`
  and to the program-byte budget when it is built.

With these rules, two threads at the same instruction and position have the
same future, so deduplication is designed to be exact. Each `Scan` automaton
examines each position once (cost factor 1). Each `Look` runs at most `L`
steps per position (cost factor `L`, its own window length). The `"aabzaby"` case is a required
regression test (§10).

**As built for `Scan` (`safex-vm`, M3).** The design above holds: the answer
is a function of the position. Its mechanics differ from the list in three
ways.
- There is no fixed `W`-wide ring. Each stop set has one automaton per call,
  which reads ahead only when a thread asks, at most the longest stop past the
  position asked about, and records the beginnings in one bit per input byte.
  It never moves backward within a call (within a line, under `each-line`), so
  an iteration's many searches share it.
- The bits are charged to `max_vm_workspace_bytes` per call
  (`len / 8` bytes per stop set); the compile-time admission check does not
  include them, since it has no input.
- The table is charged to `max_compile_steps` before it is built, and to
  `max_program_bytes`. Pricing it needs the number of characters and of
  different characters in the stops; the compiler reads them one at a time,
  copies no stop to count them, and stops reading once the price is over the
  limit. There is no `max_determinization_states` limit yet. Its columns are
  the stops' characters plus one for all others, found by binary search.

The meter charges an automaton step `1 + bits of the letter count`, and these
steps are outside the per-search `P × (N + 1)` formula: a whole call adds at
most one pass per stop set (modelled, and tested on 1 MiB inputs).

The meter is a bound on time only if the work around each charged step is
constant too. The longest stop's length is needed at every position, so it is
computed once, when the automaton is built, and the program validator checks
it. An earlier build recomputed it over all the automaton's states at each
position, which nothing charged: one 131,000-letter stop on 1 MiB took 16 s
while staying far inside `max_match_steps`. The hostile suite now holds the
matching calls it watches to a wall time proportional to the units they
charged. That is a test with a generous threshold, not a proof, and it does not
see unmetered work below its two-second floor. It does not pace `compile`, the
sweep over every budget at zero, one and the maximum, the all-maximum `replace`
in that sweep, or the sizing calls of its `forgetful()` helper. A build without
optimisation is allowed eight times as long (`build.rs` tells the suite).

The stops may be refused for two reasons: an empty set or empty stop
(`SFX-IR-001`), and `SFX-PRIM-004`. The **program** validator checks that each
table is well formed; it does not re-derive the prefix and infix rule.

The ambiguity check does not read `Scan`. It reads a second lowering in which
each scan is written out as its automaton with an internal `Oblige`
instruction (SAFEX20 §7.4); a program the VM runs cannot contain `Oblige`, and
its witness is confirmed against the program the VM runs.

**As built for `Look` (`safex-vm`, M3).** There are no window rings. A `Look`
is followed in the program by the code of its child, ending in `Match`; for a
backward window the code is reversed. A thread that reaches the `Look` runs
that code over the input itself, outward from its position, one list of
threads per character, at most `L + 1` rounds. It is charged per instruction
run, and weighs `1 + (L + 1) × (weight of the code)`, where `L` is that
window's own longest text. The instruction deduplication means this happens at
most once per `Look` per position. The characters a window reads are not
counted in `max_decode_steps`. Under `each-line` a window stops at a line
break. There is no `max_context_chars` header field: each `Look` carries its
length, which the program validator checks against the limit. The child of a
window is never lowered as a keyword trie, and unbounded repetition of
anything that can consume is refused (`SFX-LIM-003`).

**The ambiguity check and windows.** The check takes every `Look` to pass.
Removing a test can only add readings, so a pattern it accepts is unambiguous.
The reverse does not hold: a witness it finds may be one a window forbids. Each
witness is confirmed against the program with its windows, and one that fails
makes the pattern **not analysed** (`SFX-LIM-007`), which is refused under
`ambiguity: reject`. So a pattern that is unambiguous **only because of** a
window can be refused. Word boundaries are not approximated: the check tells
word characters apart, and looks for ambiguity in matches that begin or end
next to one.

## 6. The program validator, and the compiler-trust boundary

SAFEX18's validator is extended, not replaced:
- **Version and header.** The program header carries:
  - the instruction-set version, which is rejected if unknown;
  - the `extent` and the policies;
  - `W`, `L_back`, and `L_max` (the longest `Look` window);
  - the allowed-operations set.
- **Closed opcode profile.** Exactly the opcodes of §5.1, with these payload
  checks:
  - `Assert`: a kind from the closed set, a valid family and a canonical word
    table;
  - `Scan`: a well-formed automaton that satisfies the prefix and infix rule,
    with its longest literal at most `W`;
  - `Look`: a direction, and `L ≤ max_context_chars` within the header's
    window sizes. Its sub-automaton must be well formed, with no capture or
    equality instructions;
  - `EqualText`: a valid `Save` slot pair, and a bound of at most
    `max_same_text_length`;
  - `Switch`: an existing table, non-empty, strictly ascending by scalar, with
    every target inside the program;
  - `SamePrev`: no payload.
- **Counts and work.** As in SAFEX18, every count is checked in both
  directions, and validation work is charged to `max_compile_steps`.

**The trust boundary.** The validator checks structure and payloads. It does
**not** re-prove ambiguity or equality preconditions; the core establishes
those in §4.1.
- A core bug that emitted `EqualText` without its preconditions would give
  **wrong results**, but **never unbounded work**, because the meters still
  apply.
- Such bugs are found by tests and proofs (§12), not at run time.
- Programs are never serialized, never cached across processes, and never
  loaded from outside the core. If a program interchange format is ever
  added, the validator must first re-derive these preconditions.

The VM still makes these run-time checks on `EqualText`:
- the slot pair is set; if not, the thread dies;
- its end is at or after its start;
- the length is within the bound. An exceeded bound is a typed
  `SFX-INT-001`.

## 7. Regex dialects as front ends

### 7.1 An allowlist, not a translation of everything

A regex front end parses one declared dialect and maps it to IR. The
dialects are `ecmascript`, `python`, `ruby`, `pcre2` and `rust-regex`.

Each dialect has an explicit, versioned **allowlist** of constructs and flags.
The front end's own spec gives the exact dialect meaning of each entry.
**Everything not on the allowlist is rejected** (`SFX-DIA-001`). The error
names the construct and, where one exists, the SafeX primitive for its job
(SAFEX20 §4.9).

Every dialect rejects:
- general backreferences, unbounded lookaround, and captures inside
  lookaround;
- atomic groups and possessive quantifiers;
- recursion, conditionals, callouts and control verbs;
- `\K`, `\G`, `\X` and `\R`;
- locale-dependent flags such as Python's `re.LOCALE`;
- stateful flags such as ECMAScript's `g` and `y`, whose `lastIndex` state
  belongs to the host.

Dialect-specific rules:
- **ECMAScript requires the `u` or `v` flag** (`SFX-DIA-002`). Without it,
  the pattern works on UTF-16 code units, which the scalar VM cannot
  represent faithfully. For example, `/^.{1,10}$/` would accept ten emoji,
  and lone surrogates cannot be represented. ECMAScript's case-insensitive
  rule is used only where it equals a §5.1 case mode.
- **Line anchors keep their dialect's family:**
  - Ruby `^` and `$`: `start-of-line(lf)` and `end-of-line(lf)`;
  - Python `$`: `end-before-final-newline(lf)`;
  - ECMAScript with `m`: the `ecmascript` family;
  - PCRE2: its newline convention, or rejection if that is not LF.

  A dialect anchor never becomes a SafeX line position.
- **Escapes and flags keep their dialect meaning.** For example, Python's
  `\Z` is the end of the text, Ruby's `\h` is a hex digit, and Ruby's `m`
  flag is dot-all. Every allowlist entry states its meaning.
- **Bounded hard features** map only where the mapping is exact:
  - a lookbehind with a fixed maximum length and no captures becomes
    `Context`;
  - `\b` becomes `word-boundary`, with the dialect's word table.

### 7.2 Captures

Capture semantics differ by dialect. ECMAScript resets captures on each
iteration of a repetition, while Python and PCRE2 keep the last
participating value. A dialect front end declares `reset-per-iteration` or
`last-iteration`.

Where the VM cannot reproduce a dialect's rule exactly, for example in an
empty-iteration edge case, the front end **rejects** captures inside
repetition for that dialect. It never approximates them. A group that did not
participate is unset, as in the dialect.

### 7.3 The host call sets the extent

`re.match`, `re.search` and `re.fullmatch` differ only in anchoring. So do
ECMAScript's sticky flag and `test`. A dialect front end therefore takes the
host's **API mode** as an input and sets `extent` from it (§3.2). The same
pattern text under a different API mode is a different `CheckedPattern`.

### 7.4 What is claimed

**Dialect results.** On its accepted subset, a dialect front end aims to give
that dialect's results. That is claimed **only as far as the differential
evidence in §12 establishes it**. Every known difference is documented in the
allowlist and printed by `explain`.

**The resource contract.** For every `CheckedPattern` from every front end,
the VM is designed to give bounded work, bounded memory and typed failure. A
team gets that for the regexes it already has. Moving to SafeX source then
adds SafeX's readability. Like every claim here, the resource contract
carries the evidence status in §12.

### 7.5 The `rust-regex` and `ecmascript` allowlists (M7, `safex-regex`)

This section is the version 1 allowlist of the first two dialect front ends.
It lives in the crate `safex-regex`, which depends only on `safex-vm`.

**Policies.** `leftmost-first`, `ambiguity: report`, `scope: api`, captures in
repetition and lazy repetition forbidden. The host states the API mode:
`search`, `at-start` or `full-match`.

**Input.** A pattern is a Unicode scalar string, and so is every text it is run
on. `ecmascript` requires the `u` flag (`SFX-DIA-002`); `v`, `g` and `y` are
rejected.

**Accepted, with the dialect's meaning:**

| Construct | `rust-regex` | `ecmascript` (`u`) |
|---|---|---|
| Literals; escapes of syntax characters, `\n \r \t \f \v`, hexadecimal and Unicode escapes | yes (`\a`, any ASCII punctuation) | yes (`\cX`, `\0`, surrogate pairs) |
| `[...]`, ranges, negation | yes, and POSIX `[[:name:]]` | yes; `[^]` matches any scalar |
| `.` | all but LF (`s`: all; `R`: not CR either) | all but LF, CR, U+2028, U+2029 (`s`: all) |
| `\d \w \s` and negations | Unicode; ASCII under `(?-u)` | `\d`, `\w` ASCII; `\s` is the ECMAScript whitespace set |
| `\p{L}`, `\p{Lu}`, `\p{Ll}`, `\p{Nd}`, `\p{White_Space}` | yes | yes |
| alternation; `(...)`, `(?:...)`, `(?<name>...)` | yes, and `(?P<name>...)` | yes |
| `* + ?`, `{m}`, `{m,}`, `{m,n}`, greedy | yes | yes |
| `^ $` without `m` | start and end of text | the same |
| `^ $` with `m` | LF lines; CR LF, LF, CR lines with `R` | LF, CR, U+2028, U+2029, each on its own |
| `\A \z` | yes | no |
| `\b \B` | the Unicode word set; ASCII under `(?-u)` | the ASCII word set, plus U+017F and U+212A under `i` |
| flags | `i m s R u`, inline or set by the host | `i m s u d`, set by the host |

**Mappings that are not one node.** LF and ECMAScript line anchors become
windows: `^` is "not after any character except a terminator", `$` the mirror
image. A Unicode `\b` is a choice of two window pairs. A literal or set under
`i` becomes the set of its case variants, including U+017F for `s` and U+212A
for `k`. Under `i`, a non-ASCII character that simple case folding pairs with
another is rejected, as is any `\p{...}` (`SFX-DIA-016`).

**Rejected.** Everything else, each with a diagnostic (§9). Beyond §7.1:

- a lazy quantifier, unless its bounds are equal (`SFX-DIA-012`): the VM has
  no lazy repetition;
- a capture inside a quantifier that can match more than once
  (`SFX-DIA-013`). A caller that needs no captures may ask for them to be
  discarded, and then the group is accepted;
- in `ecmascript`, a quantifier with optional rounds over an item that can
  match nothing (`SFX-DIA-014`): ECMAScript discards an empty round and
  backtracks, which priority order does not do;
- stacked quantifiers (`SFX-DIA-019`), which in the other dialects would read
  as possessive (`SFX-DIA-008`), and a quantified assertion (`SFX-DIA-020`);
- anything that could match other than a whole scalar (`SFX-DIA-021`).

**Iteration.** `find all` follows the `regex` crate, which the VM reproduces:
an empty match where the previous match ended is skipped. ECMAScript's
`matchAll` keeps such a match, so `safex-regex` refuses `find all` for an
`ecmascript` pattern that can match the empty string. `split` and `replace`
are not offered by the front end.

**Leftmost-first is kept, not translated away.** A dialect pattern compiles
under `leftmost-first`. `explain` separately runs the SAFEX20 §7 check on the
same structure and, where it can, shows a text on which `leftmost-longest`
(what SafeX source would do) finds a different match.

**Budgets of the front end** (before the core's):

| Limit | Default | Error |
|---|---|---|
| pattern bytes | 65,536 | `SFX-LIM-001` |
| group depth | 64 | `SFX-LIM-002` |
| syntax nodes (each literal character is one) | 65,536 | `SFX-LIM-002` |
| capture groups | 255 | `SFX-LIM-002` |
| items in one class | 4,096 | `SFX-LIM-002` |
| class ranges, summed over the pattern | 65,536 | `SFX-LIM-002` |
| repetition count | 10,000 | `SFX-LIM-003` |

Errors are never capped in number; the pattern's size bounds them (printing
shows the first 20 and counts the rest). A limit
stops the parse. `explain` caps its findings (not errors) at 64.

**`explain` (SAFEX20 §8) in `safex-regex`.** It runs no host engine and reports
the refusals, a structural backtracking analysis, the SAFEX20 §7 check over the
same tree, a generated text on which `leftmost-longest` finds a different
match, and these findings: `SFX-RX-EXPONENTIAL`, `-POLYNOMIAL`, `-RESCAN`,
`-OVERLAP`, `-UNANCHORED`, `-PARTIAL-ANCHOR`, `-SHORTHAND`, `-END-ANCHOR` and
`-POLICY`.
- **Backtracking analysis.** A backtracking engine that fails has tried every
  path of the pattern's NFA over the text it read, so the question is the
  degree of ambiguity of that NFA. It is decided with the standard criteria
  (Weber and Seidl 1991; Weideman, van der Merwe, Berglund and Watson, CIAA
  2016; product constructions as in Allauzen, Mohri and Rastogi, DLT 2008):
  - *exponential*: some state has two different paths back to itself over one
    word (found in the pair product);
  - *polynomial*: states `p != q` have paths `p -> p`, `p -> q` and `q -> q`
    over one word (found in the triple product). A chain of `d` such pairs,
    each reachable from the one before, gives degree `d + 1` ("about n^2" for
    `a*a*`);
  - *rescan*: the same test from an added retry state that loops on every
    character, which models an unanchored search. Such a link may not pass
    through a state from which the end is reachable with no test, because an
    attempt that gets there succeeds and no later start is tried.
- **What is modelled.** The NFA is a Thompson program with branches in
  priority order, counts written out copy by copy, and one state per character
  or class; an edge carries the number of different empty paths behind it.
  Every state counts as accepting, since a path that later fails still costs
  the engine. The empty-iteration rule applies to optional rounds only: in
  `ecmascript` a round that read nothing fails. `rust-regex` does not
  backtrack, so its syntax is read with the rule of PCRE2: an empty round
  leaves an unbounded loop (`*`, `+`, `{m,}`), but `{m,n}` is written out as
  copies, and an empty copy goes on to the next one. Both have every
  ECMAScript path and more.
  `^` without `m` is passed only before the first character, and nothing is
  read after `$` without `m`. Every other assertion is assumed able to pass,
  which can only add warnings. Lazy quantifiers and captures in repetitions
  (refused by the front end) do not change the set of paths and are analysed.
- **What the verdict covers.** One search. Repeating it over a text
  (`find_all`, `matchAll`) is not analysed and can be quadratic where one
  search is linear (`a(?:a*b)?`); `explain` says so. For `rust-regex` the
  verdict is about a backtracking engine the pattern is moved to; Rust's own
  `regex` is linear, and `explain` says that too.
- **Classes are read for every engine named** (`rust-regex` only). PCRE2 in
  UTF mode reads `\d \w \s` and `[[:name:]]` as ASCII without UCP and by
  Unicode properties with it; Perl has its own sets; and `\v`, U+000B in Rust,
  is any vertical space in both. For the ambiguity analysis alone, each such
  class is the union of its readings under Rust, PCRE2 without UCP, PCRE2 with
  UCP and Perl, and a negated class the union of the complements. It is
  computed from a lower and an upper bound per shorthand (`\d`: `[0-9]` to Nd;
  `\w`: `[0-9A-Za-z_]` to the Unicode word set and category N; `\s`: ASCII
  space to `White_Space` and U+180E; a POSIX class other than `ascii`: its
  ASCII set to that plus every non-ASCII scalar). `(?i-u)` letters are folded
  as UTF mode folds them. Matching is unchanged. A larger set only adds paths,
  so the verdict is sound for each of those readings; the price is extra false
  warnings, as readings of different engines can meet in one pattern
  (`^(?:\S+\s+)*$` on U+00A0). The widened sets have their own budget, four
  times the class ranges allowed; past it, silence is "not analysed". No test
  runs Perl. The bounds are of Unicode 16.0. Under PCRE2 and Perl `$` also
  holds before a final line feed, which the model does not follow: only that
  one character can be read after it, so no loop can repeat there.
  `ecmascript` sets are not widened: the verdict is about ECMAScript engines,
  whose sets these are (checked against Node on every scalar).
- **It over-approximates.** Paths are counted without using branch order to
  stop at a success, so `(?:a|a*b)` is a "rescan" though V8 is linear on it.
  On patterns shaped like those in published packages, at most 36% of the
  flagged patterns were not observed to be slow; that is an upper bound, since
  a weak attack text looks the same as a false warning.
- **Constant factors.** With no growth, the report is "not analysed" when the
  ways through the pattern exceed 10,000; when ways times length exceeds
  100,000 (anchored) or 2,000 (a search); or when one walk between two
  characters exceeds that cap by itself. *Length* is the number of nodes of
  the compiled program, assertions, groups and empty branches included, or
  the longest walk between two characters if that is more, plus 100 if there
  is a loop. A single way is never costly by its length alone. A pattern under
  the cap is not therefore cheap: up to 100,000 steps for one character.
- **Budgets.** 512 positions, 32,768 program nodes, 4,096 kinds of character
  and 4,000,000 elementary steps (a kept product state or edge costs 8, which
  also bounds memory). Over any of them the report is "not analysed", except
  that pairs already found stand, with the degree as "at least" (also when
  only the search's rescan was found: "at least n^2", never "rescan").
- **Counts that do not fit.** Then, and when the constant factor is over its
  cap, the pattern is read once more with every count over 3 turned into a
  loop. A growth found only there is reported as "possible"
  (`SFX-RX-POSSIBLE`), with no degree.
- **It fails closed.** "Nothing found" is reported only when every part of the
  regex is in the NFA, both criteria ran to the end and the constant factor is
  under its cap. A refused construct (lookaround, backreference, atomic group,
  a count over the limit and so on) gives a finding or "not analysed", and its
  body is still looked into. "Nothing found" is a statement about this NFA
  model under the semantics above. It is not a safety verdict, and it does not
  mean fast: an engine may differ from the model, and may be slow by a
  constant factor on a long text.
- **Differs from SAFEX20 §8:** the SafeX source rendering is offered only when
  the ambiguity check passes and every construct has a spelling, and it is
  **not** compiled by this crate, which does not depend on the SafeX front
  end. A word boundary has no spelling as a position, so it gets none.
- **Gap:** no test in the repository re-parses the rendering with the SafeX
  front end; it has only been checked by hand against a development copy.

**Unicode version: a stated difference from the host.** The classes and case
folding are those of **Unicode 16.0** (`UNICODE_VERSION`, from
`regex-syntax` 0.8), whatever engine the regex came from. A host on a later
version differs on the characters added since: Node on Unicode 17 has more
letters under `\p{L}` and more case pairs under `iu`. `explain` says so
(`SFX-RX-UNICODE-VERSION`) where a pattern depends on it, and a test pins the
version.

**`{0}`.** As `regex` does, the Rust dialect gives no slot to groups repeated
zero times after the last group that can take part; ECMAScript keeps them.

## 8. Other front ends

A front end may be written in any language and may define any syntax. It
could be a Python-like text syntax, a builder API
(`seq(lit("#"), optional(spaces), …)`), or a domain notation. Its contract:

1. Produce IR with source spans and the header of §3.2. It can do this
   in-process in Rust, or serialized (§3.5) through a native extension.
2. Never execute anything itself, and never fall back to a host regex engine.
3. Render core diagnostics with the spans it supplied, under the escaping
   rules of SAFEX20 §3.
4. Pass a shared front-end conformance suite. For a corpus of patterns written
   both in SafeX and in the new syntax, the two versions must produce IR with
   the same results on generated inputs.

## 9. Diagnostics

Core and validator diagnostics carry:
- a stable ID;
- the IR node path;
- the front end's span for that node;
- a one-sentence explanation;
- for ambiguity, the shortest witness (SAFEX20 §7.2).

All front ends share the same IDs. This spec adds:

| ID | Meaning |
|---|---|
| `SFX-IR-001` | Malformed or non-canonical serialized IR |
| `SFX-IR-002` | Unknown IR or instruction-set version |
| `SFX-IR-003` | A node in a place §3.4 forbids |
| `SFX-IR-004` | A referenced capture inside a repetition |
| `SFX-IR-005` | A reference to an undefined or later capture, to one inside a context or a repetition, or to one not present on every path that reaches the reference |
| `SFX-IR-006` | An unresolved parameter in a finished pattern |
| `SFX-IR-007` | An inconsistent policy combination |
| `SFX-OP-001` | An operation the pattern's allowed-operations set excludes |
| `SFX-DIA-001` | A dialect construct, flag or escape not on the allowlist |
| `SFX-DIA-002` | ECMAScript without `u` or `v` |
| `SFX-DIA-003` | Malformed pattern |
| `SFX-DIA-004` | Backreference |
| `SFX-DIA-005` | Lookahead |
| `SFX-DIA-006` | Lookbehind |
| `SFX-DIA-007` | Atomic group |
| `SFX-DIA-008` | Possessive quantifier |
| `SFX-DIA-009` | Unsupported or stateful flag |
| `SFX-DIA-010` | Recursion or subroutine call |
| `SFX-DIA-011` | Conditional |
| `SFX-DIA-012` | Lazy quantifier |
| `SFX-DIA-013` | Capture inside a repetition |
| `SFX-DIA-014` | Repetition over a possibly empty item (ECMAScript) |
| `SFX-DIA-015` | Unsupported word boundary form |
| `SFX-DIA-016` | Case-insensitive matching beyond the supported folding |
| `SFX-DIA-017` | Class set operation or nested class |
| `SFX-DIA-018` | Unicode property not on the allowlist |
| `SFX-DIA-019` | Stacked quantifier |
| `SFX-DIA-020` | Quantified assertion |
| `SFX-DIA-021` | A match that need not be whole Unicode scalars |
| `SFX-DIA-022` | A class that matches nothing |
| `SFX-DIA-023` | Control verb or callout |
| `SFX-DIA-024` | Pattern bytes that are not UTF-8 |

## 10. Acceptance evidence

1. **IR decoder:** fuzzing and property tests on the serialized form. Every
   malformed, non-canonical or over-budget input is rejected, and nothing is
   allocated before the length check.
2. **IR and program validators:** a negative test for every rule in §3.4 and
   §6, plus well-formed edge cases.
3. **Core checks:** a test at each precondition's boundary, and one just past
   it. Mutation controls must show that the tests catch a core that omits
   each check.
4. **VM:** an independent oracle in the style of SAFEX05 and SAFEX15, covering
   the new opcodes and both match policies. It includes:
   - the `"aabzaby"` regression;
   - greedy `a+` under `leftmost-first`;
   - the leftmost-longest case with a later start;
   - a mutation control that shares `Scan` state across threads, which the
     oracle must catch.
5. **Cross-front-end equivalence:** the same patterns written in SafeX and in
   each regex dialect give equal results on generated inputs, wherever both
   accept them.
6. **Dialect fidelity:** differential tests of each allowlist against that
   dialect's real engine, under each API mode. Every disagreement is either a
   bug or a documented difference.

## 11. Implementation order (Rust)

Each step ships with its evidence in the same PR, not afterwards.

1. The IR types, the IR validator with the placement rules, and the
   serialized form, with the decoder fuzzed.
2. Lowering for the v0-equivalent nodes, reusing the existing compiler and the
   SAFEX18 validator. v0 compact notation becomes a front end over the IR.
3. The SafeX front end (SAFEX20), the core checks and the ambiguity checker.
4. The new opcodes, one per PR, each with its validator rule and oracle. The
   windows (§5.3) land with whichever of `Scan` and `Look` comes first.
5. The ECMAScript front end (`u`/`v` only), then Python, Ruby and PCRE2, each
   with its own allowlist spec.
6. Native extensions for Node, Python and Ruby. They also carry the
   serialized-IR entry point for front ends written in those languages.

## 12. Evidence status

SafeX is held to the VER evidence ladder
([VER00 §3](VER00-verified-shipping-program.md#3-the-evidence-ladder)), like
any other shipped code. Each rung counts only when it passes. A rung that has
not passed is reported as `not-live`, never as a pass. In this spec, and in
anything published about it, "safe" means a claim whose evidence has passed.
A claim without that evidence is called **modelled** (argued in the spec) or
**`not-live`** (not yet built or checked).

**Status on 22 December 2026.** Nothing in this spec is implemented, so every
v1 claim is `not-live`. The column "v0 today" shows what the existing checked
v0 engine already has. Stage 2 climbs the VER ladder for SafeX itself: it
writes each claim as a Warrant `claim` or `bound`, then adds the property
tests, fuzz targets, independent oracles with negative controls, proofs and
microbenchmarks that VER00 requires. That work is tracked in GitHub issues.

**The `safex-vm` crate (23 December 2026).** The paragraph above is the
specification's own starting point. The crate implements part of v1, and the
tables below say which evidence it has. The labels mean this and nothing more:

| Label | What ran |
|---|---|
| `tested` | Unit, property or hostile tests in the crate, with the negative controls named |
| `fuzzed` | `tests/fuzz_targets.rs` on the repository's VER06 engine, with coverage reported by the targets themselves |
| `cross-checked` | Agreement with an implementation that shares no code (the exhaustive oracle, `regex`, PCRE2 or `z3`), on the inputs named |
| `bounded-proof (kani, B)` | A Kani harness proved the statement for every input **up to the bound B**, and says nothing beyond it |

None of these is a proof of a claim in general. The fuzz engine is weaker
than instrumented fuzzers: its coverage is IR node kinds, diagnostics and
what each instruction did; its mutation schedule is weaker than the algebra
VER06 specifies (§9.4 #7); it cannot stop a hang or see memory exhaustion;
and no address sanitizer runs (the crate is `forbid(unsafe_code)`).

The long campaigns of 23 December 2026 (each `long_*` test, release build with
`overflow-checks` and `debug-assertions` turned on, one campaign at a time):

| Target | Iterations | Admitted | Edges (target-reported) | Crashes, timeouts, out of memory | Time |
|---|---|---|---|---|---|
| `ir_bytes` | 3,000,000 | 1,171 | 3,017 | 0, 0, 0 | 511 s |
| `smith_ops` | 1,000,000 | 1,098 | 3,337 | 0, 0, 0 | 218 s |
| `differential` | 3,000,000 | 1,289 | 3,427 | 0, 0, 0 | 298 s |
| `generate` | 500,000 | 1,245 | 3,420 | 0, 0, 0 | 367 s |
| `budgets` | 1,000,000 | 89 | 145 | 0, 0, 0 | 28 s |

The Kani harnesses (`cargo kani -p safex-vm`, Kani 0.69.0, CBMC 6.11.0):

| Harness | What it proves | Bound |
|---|---|---|
| `vm::proofs::the_meters_only_go_up_and_stop_at_their_limits` | The step and decode counts never wrap or pass their limits, and a spent budget refuses | 2 charges and 1 decode, any `u64` limits and amounts, from any counts within them |
| `generate::proofs::generation_work_stops_at_its_limit` | The same for the generation work count, and after a refusal a charge of nothing is refused too | 2 charges, any `u64`, from any count within the limit |
| `validate::proofs::an_accepted_arena_is_one_tree` | The arena check the validator runs never panics, and accepts only one tree: no index out of range, no cycle, no shared node | 1 to 4 nodes, up to 2 children each, any indices and root |
| `validate::proofs::canonical_ranges_are_scalars_in_order` | An accepted set table holds only scalar values, in order and apart | up to 2 ranges, any `u32` ends |
| `validate::proofs::a_delimiter_leaves_a_range_and_nothing_else_does` | Splitting a range at a `nested` delimiter drops exactly that value | one range and delimiter, any `u32`; not the vector handling around it |
| `generate::proofs::the_line_limit_is_where_find_ends_the_line` | The line limit of a stop search is where `find` ends the line | texts of 4 bytes from `a`, LF, CR |

**No bounded proof, although tried:** the Pike VM's thread list, its
leftmost-longest selection, the stop automaton and the keyword trie. Kani did
not finish on them (vectors, reference counts and maps), even for programs of
two instructions. A validated program never indexing out of bounds is not
proved either.

For `text up to` they are:

| Weakness | What is meant to prevent it | Tests that ran | Status |
|---|---|---|---|
| CWE-1333 (super-linear time) | One forward pass per stop set; the meter; constant unmetered work per position | 1 MiB with no stop and with a near-stop everywhere; a repeated scan that never stops, linear over `find_all`; a 131,000-letter stop on 1 MiB under both match policies; wall time against charged units on the matching calls the hostile suite watches (not `compile`, the budget sweep, the all-maximum `replace`, or `forgetful()`) | `tested` (`hostile.rs` `text_up_to_*`, `a_long_stop_costs_no_more_at_each_position`, `many_stops_and_many_empty_lines`); the bound is modelled |
| CWE-400/770 (memory) | Table priced before building, without copying the stops; bits charged per call | Counting allocator in the hostile suite; oversized stops refused within 64 KiB of allocation | `tested` (counting allocator; `oversized_stops_are_refused_without_copying_them`) |
| CWE-129/125 (indexing) | Table shape checked by the program validator; no `unsafe` | Malformed tables refused; fuzzing | `tested` (`program.rs` negative tests); `fuzzed` |

For `after` / `before` windows and word boundaries:

| Weakness | What is meant to prevent it | Tests that ran | Status |
|---|---|---|---|
| CWE-1333 (super-linear time) | Bounded length; factor `L` in the weight; every instruction metered | The longest window at every position of 1 MiB ends in a typed error; small inputs stay within the modelled bound | `tested` (`the_longest_window_at_every_position`); the bound is modelled |
| CWE-400/770 (memory) | Fixed lists, admitted with the workspace | Counting allocator in the hostile suite | `tested` (counting allocator) |
| CWE-674 (recursion) | A window holds no window; simulation uses a list | Nesting refused (`SFX-IR-003`) | `tested` (`what_a_window_may_hold`) |
| CWE-129/125 (indexing) | Program validator checks each window's code stays inside it; no `unsafe` | Fuzzing | `tested`; `fuzzed` |

For `the same text as` (`EqualText`):

| Weakness | What is meant to prevent it | Tests that ran | Status |
|---|---|---|---|
| CWE-1333 (super-linear time) | Bounded capture; factor `K` in the weight; one thread per (instruction, progress); one start | Comparisons at the longest bound, 16,000, and 1 MiB of near misses; 256 comparisons live at once on 1 MiB ends in a typed error; inside a repetition and on empty captures over 1 MiB; steps within the modelled bound on 80,000 generated inputs | `tested` (`equality_on_the_longest_captures`, `equality_with_every_comparison_distance_live`); `fuzzed`; the bound is modelled |
| CWE-400/770 (memory) | Comparison states charged to the workspace as they are made; copies priced before they are written | Counting allocator in the hostile suite; copies of copies 40 deep refused; too little workspace is a typed error | `tested` (`copies_of_copies_are_priced_before_they_are_written`) |
| Wrong results (an ambiguity accepted) | SAFEX20 §7.3 item 5, fail closed | Brute force over all strings to length 5 on 20,000 accepted patterns, refusals as the control; agreement with an exhaustive matcher, and with PCRE2 backreferences (a local, ignored test) | `tested` (`no_accepted_pattern_has_two_results`); `cross-checked` (oracle, `equality_agrees_with_pcre2`); `fuzzed`; soundness is modelled |

For `nested`:

| Weakness | What is meant to prevent it | Tests that ran | Status |
|---|---|---|---|
| CWE-674 (recursion) | Depth bounded by `max_nesting_depth_match`; expanded by a loop into flat code | A depth of 4 x 10^9 is refused (`SFX-LIM-004`), the limit plus one is refused (`SFX-LIM-003`); 64 KiB stack in the hostile suite | `tested` (`every_restriction_has_its_refusal`, 64 KiB stack) |
| CWE-1333 (super-linear time) | `P` linear in the depth; ordinary instructions only | Full depth and 1 MiB of openings at every position: answered or a typed error | `tested` (`nesting_at_the_depth_limit_on_a_megabyte`); the bound is modelled |
| CWE-400/770 (memory) | Size priced before lowering | Counting allocator in the hostile suite | `tested` (counting allocator) |

For input generation (§4.4):

| Weakness | What is meant to prevent it | Tests that ran | Status |
|---|---|---|---|
| CWE-400/770 (unbounded generation) | Finite `GenerationLimits` per call, charged before the work; typed errors | 10,000-level and 5,000-keyword patterns, loop counts past the text cap, copies of a capture, budgets of zero, an exponential product, all under the counting allocator on a 64 KiB stack; a fuzz target | `tested` (`generation_on_huge_and_deep_patterns_stays_within_budget`, budget tests); `fuzzed` (`generate`); `bounded-proof (kani, 2 charges)` for the work meter |
| Wrong results (a claimed example, miss or difference that is none) | Every text is judged by the VM; witnesses are run through both patterns | 20,000 seeded patterns for examples and near misses, and 20,000 pattern pairs for `compare`, against the exhaustive matcher, with broken generators as controls; differentials with `regex` and (local, ignored) PCRE2 | `tested` with broken-generator controls; `cross-checked` (oracle, `regex`, PCRE2); `fuzzed` |

For `leftmost-first`, the meters and limits are unchanged (CWE-1333, CWE-400).
Its semantics is tested against the `regex` crate on generated patterns; the
memo's soundness under it is `tested`
(`remembering_dead_states_changes_no_result_under_leftmost_first`,
`negative_controls_broken_memos_are_caught`), not proved.

For the start skip (§5.2):

| Claim | Tests | Status |
|---|---|---|
| The skip keeps answers, `Usage` and errors | Differential runs, skip on and off, over generated patterns and texts. The first of each case's three texts, and the long-run texts, are also run under every smaller step, decode-step and live-thread limit (a sample of them when the use is above 800); six broken variants as negative controls | `tested` (`skip_tests.rs`, `skip_scan.rs`); exactness is modelled |
| The built-in byte scan passes no possible match and counts exactly | Against a walk over `char`s and against the byte-at-a-time loop, every set shape, across chunk edges and caps inside characters; five wrong scans as negative controls | `tested` (`skip_scan.rs`) |
| An injected scanner cannot change a checked search | Scanners that land late, before the offset, past the cap or past the text, inside a character, or miscount, also absurdly; the trusted route rejects all but the late one, which still cannot be charged past a limit | `tested` (`skip_tests.rs`, `conformance`) |
| A scanner is handed no more than the budget pays for | A recording scanner under a small step budget, on both routes; a skip that ignores the budget and one that hands over the whole window as negative controls | `tested` (`skip_tests.rs`, `hostile.rs`) |
| What injected scanners are handed past the offset is linear in the text, summed over a call | A recording scanner, handed the text from the offset only, on a text that makes it be asked once every three bytes, and on one with no member, on both routes; a skip without the growing window as the negative control | `tested` (`skip_tests.rs`); the bound is modelled |

The sweep does not take the workspace, output or result budgets, which the
skip cannot move: the workspace is admitted before the search; the one charge
against it during a search is `EqualText`'s, and a `search` pattern refuses
that instruction; the skip never writes the memo; and output and result bytes
follow the matches.

### 12.1 Work a match call does that no step pays for

Setting a call up costs `O(P)`: the workspace lists, one scan bit set for each
`text up to` table, and the longest window. With 2,000 such tables a call on a
one-letter text takes about 80 microseconds in a release build, whatever it
charges, so many short calls (as input generation makes) run far slower per
step than one long call. It is bounded by the program's budgets. It is left as
it is: pooling the workspace across calls would change the API.

Compiling a pattern for an unanchored search walks the start closure once to
build the skip set, and reads each class's ranges once however many of its
instructions name that class. So it is bounded by the program as counted, and
is not charged separately.

Compiling also makes a 128-bit ASCII map of each class, 16 bytes a class and at
most 128 operations to fill. The maps and the skip set are **not** counted in
`max_program_bytes` or `max_compile_steps`: they are small, and bounded by the
program, which is counted. So which patterns compile, and every `Usage`, are
what they were without them.

### 12.2 The CWE matrix for the VM (VER00)

| CWE | How `safex-vm` excludes it | Evidence | Gaps |
|---|---|---|---|
| 1333 super-linear time | No backtracking; one thread per instruction; every step metered | `tested`: `meters.rs` `adversarial_inputs_stay_linear`, `work_stays_under_the_modelled_bound_up_to_ten_thousand_scalars`, `hostile.rs` pace watch. No bounded proof of the thread list | The `P x K x (N + 1)` formula is modelled. Setting up a call costs `O(P)` and is not charged |
| 400/770 resource use | A size a caller chooses is held to a budget before anything that grows with it is allocated. `try_reserve` covers only part of what is then allocated: a match call's thread lists, stacks, scan bit sets, memo and returned results; the ambiguity check's large growing tables; `compare`'s `seen` map and `nodes` list, and its alphabet's cut points; and `worst_case`'s stretched texts | `tested`: the counting allocator in `hostile.rs`; `oversized_stops_are_refused_without_copying_them`; `every_budget_at_zero_one_and_the_maximum`, `repeating_nothing_lists_no_rounds`, `worst_case_charges_for_a_text_before_building_it`; `fuzzed`; `bounded-proof (kani, 2 charges, any u64)` that the step, decode and work meters stop at their limits | No `heap` bound proof. No fuzz target measures memory: `fuzzed` here means a breach is a typed error (`budgets`), not that memory stays within a budget. Ordinary allocation, whose failure aborts, remains for: the validator's tables (bounded by `max_ast_nodes`); lowered instructions, tables and worklists (`max_instructions`, `max_program_bytes`, `max_compile_steps`); scan automata and keyword tries (`max_compile_steps`); the automata written out for the ambiguity check, which are built before `max_instructions` is looked at (bounded by `max_compile_steps`, through the tables they come from); the validator's copy of a `nested`'s content set, made before the copy is charged (bounded by `max_class_ranges`, already charged for the set itself); what the `Ir` builders copy from their arguments, before any limit exists; a match call's capture-slot vectors (`Rc::new` and `Rc::make_mut` in `vm.rs`) and the capture-name map `replace` builds (`max_capture_slots`); the ambiguity check's `vec!` tables, its shared (`Rc`) copies of slots, marks and closures, and its ordered maps and sets; the kernels and closures of `compare` (`generate/compare.rs`: of its containers only `seen` and `nodes` use `try_reserve`) and its other small lists; the copy of the pattern `Generator::new` keeps; generation's tables, sets and lists about the pattern and its results; and the texts generation builds (`max_text_bytes`), including the `Vec<char>` copy `worst_case` makes of one (4 bytes a character) and the copy and joins `examples` makes before charging for them, up to about 3 times `max_text_bytes` at once. See "Raising a size limit" below |
| 674 recursion | Arena IR and explicit worklists | `tested`: `trees_a_million_deep`, `deep_trees_need_no_stack`, 64 KiB stacks | No analyzer or `depth` proof |
| 835 infinite loop | Positions only advance; one visit per instruction per position | `tested`: `loops_that_consume_nothing`. No bounded proof of the thread list | Beyond the bound, untested inputs; no timeout in the fuzz engine |
| 409 amplification | Sizes computed before building | `tested`: `repetition_bounds_that_overflow`, `expansion_budgets_are_sfx_lim_004`, `copies_of_copies_are_priced_before_they_are_written` | |
| 190/191/197/681 integers | Checked or saturating arithmetic; overflow checks in the test build | `tested`: `bounds_are_checked_arithmetic`, `a_spent_budget_of_every_u64_refuses_another_step`, `sizes_past_u64_max_are_over_maximal_limits`, `a_saturated_size_is_over_a_budget_of_every_u64`; `bounded-proof (kani, 2 charges)` for the meters, `(kani, 2 ranges)` for `canonical_ranges` | No cast lint gate |
| 129/125/787 indexing | Program validator; no `unsafe` | `tested`: the negative tests in `program.rs`; `fuzzed` | No proof that a validated program never indexes out of bounds |
| 248/617 panic | Typed errors | `fuzzed`: a panic is a failure in all five targets | No lint gate on `unwrap`/`expect` |
| 20/1284/1286 input validation | Closed node catalog; validator before lowering | `tested`: `rejections.rs`, `malformed_arenas_and_unsupported_nodes`; `fuzzed` (`ir_bytes`). `bounded-proof (kani, up to 4 nodes, up to 2 children each)` for the tree shape | |
| 502 deserialization | The crate has no serialized IR decoder | `not-live` | The decoder is not built |
| 176/180/838 Unicode | Scalar-based processing | `tested`: `line_breaks_and_scalars_at_the_boundaries`, `windows_at_the_edges_and_across_multi_byte_characters`; `fuzzed` with multi-byte letters | |
| 1007/451 homoglyphs, bidi | A source-language rule | Not this crate | |
| 185/186/625/777 wrong pattern | Explicit extent; ambiguity check; generation and `compare` | `tested`: `whole_text_is_part_of_the_program_not_a_filter`, `compare_finds_what_hand_written_patterns_get_wrong`; `cross-checked`: `checker_agrees_with_brute_force`, `tests/z3_crosscheck.rs` (`#[ignore]`: run by hand with `z3`, not by `BUILD`; 2,000 capture-free patterns, texts to 5 letters, with a weakened encoding as the negative control), `vm_agrees_with_the_oracle`, `regex` | |
| 117/116/93 injection | Templates are data; lines exclude CR and LF | `tested`: `template_text_that_looks_like_syntax_stays_literal`, `nothing_is_between_cr_and_lf` | Other control characters are the caller's job |
| 22/23/59/73/367 paths | The crate does no file I/O | `not-live`: no capability audit has run | |
| 345/353/494/829, 209/532 | Loading and reporting | Not this crate, or `not-live` | |

**Raising a size limit (CWE-770).** A budget gives a typed error only if the
process can still allocate what the budget allows. Because much of the memory
above is allocated infallibly, raising a size limit trades a typed error for a
possible allocation abort. Keep the limits for untrusted patterns at or near
the defaults. Measured with every limit at `u64::MAX`, on the
patterns that were measured: **lowering** peaked at about **750 to 1000 bytes
per instruction, depending on the pattern** (2^22 instructions take about 3 to
4 GiB; 2^24 needed more than 12 GB), and `worst_case` with unlimited work
peaked at about 8 times the length of the text. These are measurements on one
64-bit machine, not bounds.

**The ambiguity check can use far more than lowering.** Its memory grows with
the pairs of states it visits, about `p × q` for two parts of `p` and `q`
instructions. `choice(seq(repeat("a"*2000, 0, ∞), "b"),
seq(repeat("a"*1999, 0, ∞), "c"))` allocates about 1.18 GiB of heap at its
peak, about 300 KB per instruction, with every limit at its maximum (accepting
it takes a `max_ambiguity_check_bytes` of about 1.9 GiB). Of the byte limits, only
`max_ambiguity_check_bytes` bounds this memory, so anyone raising limits should
size that one explicitly.

| Claim | Required evidence (VER rung) | v0 today | v1 (`safex-vm`) |
|---|---|---|---|
| Every call terminates, and its work stays within its meter (CWE-1333, CWE-400) | Unit tests, property tests, fuzzing, a `bound` proof at or above the VER00 §9.1 floor for denial-of-service classes, microbenchmarks against the proved bound | Meters implemented. Unit tests and bounded-domain model checks (SAFEX15). No property tests, fuzzing or proof | `tested`; `fuzzed`; `bounded-proof (kani, 2 charges)` for the meters only. No bound proof or microbenchmark |
| The `P × K × (N + 1)` cost formula | Proof (E5 bounds), with the formula stated as a concrete inequality | Modelled for `P × (N + 1)` | Modelled |
| Memory stays within the workspace and thread budgets (CWE-770) | Property tests, fuzzing, `heap` bound proof | Accounted and unit-tested | `tested` (counting allocator). Not fuzzed: no target measures memory. No proof |
| No recursion on hostile nesting (CWE-674) | Analyzer plus `depth` bound proof | Not established | `tested`. No analyzer or proof |
| Every budget breach is a typed error, never a no-match or fallback | Unit tests, property tests, fuzzing with negative controls | Unit-tested | `tested`; `fuzzed` (`budgets`, with a swallowed error as the negative control) for match and iteration steps, decode steps, input, live threads, workspace, matches, output, results, template parts, compile steps, instructions, IR nodes and ambiguity steps. A compile budget reports no need, so it is bisected to the smallest limit that compiles; two needs are known in advance: an ambiguous pattern under `reject` is refused at any ambiguity budget, and every node is priced, one under `{0,0}` included, so compile steps and instructions have an exact edge there. Negative controls: an accepted exhaustion and an unchecked per-node budget. The other limits and generation's budgets: `tested` only |
| Results equal the specified semantics | Independent oracle (property tests), proof | Bounded-domain conformance (SAFEX05, SAFEX10, SAFEX15) | `cross-checked` (oracle, `regex`); `fuzzed` (`differential`). No proof |
| Deduplication is exact (§5.2, §5.3) | Oracle with mutation controls, proof | v0 opcodes only, bounded-domain | `cross-checked` (oracle, with mutation controls); no bounded proof |
| The ambiguity checker never accepts an ambiguous pattern | Brute-force oracle, property tests, proof | Not applicable | `cross-checked` (brute force, `z3`, bounded lengths); `fuzzed`. No proof |
| The IR decoder rejects every malformed input, allocating nothing first (CWE-502, CWE-789) | Fuzzing, property tests, proof | Not applicable | `not-live` (no decoder; the in-memory IR validator is `tested` and `fuzzed`) |
| Program validator accepts only well-formed programs | Negative tests for every rule, fuzzing | SAFEX18 negative tests | `tested`. Not fuzzed: the program validator sees only compiler output (`ir_bytes` fuzzes the IR validator, not this one) |
| The core does no I/O and uses no ambient host service (CWE-22 and related) | Capability audit (E0), analyzer, locked-box observation | Not established | `not-live` |
| Dialect front ends agree with their engines on the accepted subset | Differential tests only. This claim can never be proved, because the dialects have no formal semantics here | Not applicable | `not-live` in `safex-vm`, which holds no front end. `safex-regex` (§7.5): `tested`, `fuzzed` and `cross-checked` (`regex`; PCRE2 and Node in `#[ignore]` tests run by hand), on the inputs those tests name |

No README, product page or paper may describe a `not-live` or modelled claim
as safe or verified, and `tested`, `fuzzed`, `cross-checked` and
`bounded-proof` are not to be read as "proved".

### A search that requires the start of the text

If every route from program entry to a consuming instruction or `Match` first
passes `StartOfText`, the VM may search only at offset zero. A bounded walk of
the lowered program records that fact at compile time; it follows zero-width
control flow and conservatively declines an instruction it cannot establish.
Line-start assertions do not establish text-start anchoring. A consuming or
matching route without the assertion disables the optimization.

This is an execution optimization, not a change of the declared extent or API.
A `search` still admits `find_all`, `split`, and `replace`; its results and
capture semantics are preserved. A short anchored miss need not decode the rest
of the input. Charged steps describe the work actually performed, and remain
within the existing upper bound.

### Ambiguity-check container and comparison accounting

The derivation check includes a vector's minimum initial allocation in its
memory charges, in addition to growth headroom. Paying twice for one logical
element alone does not cover a fresh small vector's capacity.

At a closure merge, comparisons of saved capture slots and text-up-to
obligations are charged before comparing their elements. Count only as many
same-obligation arrivals as the two-arrival rule needs, and stop immediately
on a duplicate. Exhaustion remains `not analysed`; no comparison performed
before its charge may be used to decide a result.

### H1 interpreter throughput without accounting changes

The interpreter may separate uncommon state handling from its common path and
inline small budget and state helpers. Such a change must preserve the order
and amount of each charge, typed exhaustion errors, workspace reservations,
thread priority, captures and match results. No unsafe indexing or unmetered
execution path is introduced.

Performance evidence must identify the compared revisions, build profile,
haystacks and sampling plan. Keep the historical H1 baseline, corpus selection
and per-row VM classification reproducible. Continued profiling has no fixed
ratio stopping target; investigate slow patterns individually. Short diagnostics
are distinct from publication-length measurements and cannot establish that
every workload improved.

Closure dispatch can also be inlined to avoid passing a thread's captures and
search position across a call boundary for every consumed scalar. The same
instruction sequence and per-instruction checks must still execute.

A closure's single immediate successor may stay in a local variable instead
of being pushed onto and immediately popped from its pending-branch stack.
Pending alternatives retain their priority order. Every visited instruction
still runs the same deduplication, memo, budget and trace checks; branch
reservation and workspace admission remain conservative.

### Defer provisional memo marks

Iteration may defer a bounded prefix of provisional `(instruction, offset)`
marks until the candidate match either extends or the prefix fills. Extending
the match discards these provisional marks without building hash tables. A
full buffer is flushed in visit order and the rest of that candidate's marks
use the existing direct path. Search completion flushes every retained mark
before making it available to the next search.

Reserve the one fixed-capacity buffer fallibly, only when it is first needed,
and charge its full capacity against the same memo workspace budget before use.
If room or allocation is unavailable, use direct recording. Retained capacity
remains charged even when its length is zero. The buffer never grows.

Only proven dead states may prune future searches. Per-instruction and decode
charges are unchanged. The reported memo peak includes the retained buffer;
under tight memory a different subset of optional marks may fit, and any extra
execution remains metered. No raw corpus pattern belongs in benchmark reports
committed to the repository.

### Regex adapter result allocation

Regex group numbering is preserved even when captures are discarded. Each
reported group therefore occupies an optional range slot, including `None`
placeholders. Before converting any match, the adapter checks the result-byte
limit with checked arithmetic for the simultaneous retained core results and
converted match headers and group slots. Conversion reserves output and group
vectors fallibly and exactly; overflow or insufficient room is a typed
`ResultBytes` error. This conservative peak check can refuse a conversion whose
final result alone would fit. A failed conversion never becomes a non-match.

The regex front end's `max_class_items` counts written literals, ranges and
shorthands once each, including Rust's initial literal `-` and `]` forms.
Class negation and the closing bracket are not items. Admit each item against
that limit before appending its range or expanding its shorthand. Refusal is a
typed front-end parse-limit diagnostic, independently of pattern-byte limits.
