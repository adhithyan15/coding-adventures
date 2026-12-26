# BF08 — Brainfuck: observable behaviour on every IIR engine, and its evidence

**Status:** Draft. **Issue:** #23329 (child of #22579), item G1.
**Depends on:** BF04 (front end), BF07 (AOT chain), LANG76 (byte tape),
LANG83 (trap kinds), LANG107 (typed errors, §2.13).

## 0. What this spec is for

"Brainfuck works on every engine" is a claim.  This document makes it
checkable: it says what a Brainfuck program *means* as something you can
observe from outside (§1), and how a harness proves, engine by engine, whether
that meaning is kept (§2 to §6).  The harness records today's truth, including
every place an engine diverges.  It fixes nothing.

## 1. Observable behaviour

A run of a Brainfuck program `P` with standard input `I` (a byte string) has
exactly one of three observable results:

```
    returned(stdout, status 0)        the program reached its end
    trapped(stdout, kind)             it did something illegal
    refused(line, column, reason)     the front end would not compile it
```

`stdout` is a byte string.  Nothing else is observable: not the tape, not the
pointer, not timing, not stderr beyond the trap report.

### 1.1 Semantics table

| Topic | Rule |
|---|---|
| Cells | 8-bit unsigned.  `+` and `-` **wrap** (255 + 1 = 0, 0 - 1 = 255).  Wrapping is explicit: it is to be expressed with the wrap ops of #23312 (`int_add_wrap`, `int_sub_wrap`).  Until those are wired through, the front end uses its current ops and truncates to a byte at the tape. |
| Tape | 30,000 cells, indexes 0 to 29,999, all 0 at the start.  The pointer starts at 0. |
| Off the tape | Moving the pointer off either end is **allowed**, any distance, as long as no cell is touched.  Reading or writing a cell while the pointer is outside 0 to 29,999 (`+`, `-`, `.`, `,`, `[`, `]`) is a **`Trap.Bounds`** (LANG83 kind 1). |
| Input `,` | Stores the next byte of `I`, unchanged.  No decoding, no newline translation. |
| End of input | `,` stores **0**, and keeps storing 0. |
| Output `.` | Appends the cell's byte to stdout, unchanged.  No encoding, no newline translation. |
| Traps | Output written before the trap is part of the result and is flushed. |
| Other characters | Every character that is not one of `><+-.,[]` is a comment. |
| Unmatched bracket | `refused`, with a 1-based line and column.  A stray `]` reports its own position.  An unclosed `[` reports the position just after the last character of the source (end of input). |
| Nesting limit | Loops nested up to **83** deep are accepted.  84 or more is `refused` with reason `nesting-limit` (the parser's rule-depth cap of 170; the position it reports is not meaningful). |

**Where the 30,000 limit is enforced.**  No engine knows it.  The front end
(`lower_brainfuck_for_aot`) declares the tape in the module as
`alloc_bytes 30000` and accesses it with `load_byte` / `store_byte`, whose
bounds are the buffer's own length (LANG83 A2 "Byte memory").  An engine only
has to bounds-check byte buffers.  The legacy `BrainfuckVM`, which runs the
un-lowered `load_mem` / `store_mem`, checks its own `tape_size`.

Running out of time or memory is not a Brainfuck meaning.  A corpus program
always terminates and is small.

### 1.2 Exit status

* `returned` is exit status **0**.  An in-process engine (VM, JIT, Wasm) has no
  process, so its status is the value `main` returns, which is 0.
* `trapped`: the observable is the **kind**, not a number.  LANG107 §2.13 E7
  makes the kind mandatory in every column and says exit statuses are never
  compared across engines (abort, JVM and CLR differ); LANG83 "Trap semantics"
  says only that a compiled program exits **non-zero**.  So the rule here is:
  a compiled artifact that traps exits non-zero (a signal counts), and no
  particular number is required.  There is no trap-to-number table to
  implement, and this spec does not invent one.  (LANG107 E7a, about budget
  endings in artifacts, is a draft amendment that is not on `main` yet; it
  agrees: exit status is not compared.)

### 1.3 How each engine reports a trap

The channel is LANG83's (PR1b table).  The harness has one strict parser per
column.  A failure that does not parse to a kind of the closed table is not a
trap: it is a `crash`.

| Engine | Trap report |
|---|---|
| native, LLVM | stderr line `trap: <kind>`, non-zero or signal exit |
| Wasm | the kind id passed to `env.__trap` |
| JVM | `java.lang.RuntimeException: <kind>` on stderr, non-zero exit |
| CLR | `System.Exception: <kind>` on stderr, non-zero exit |
| BEAM | the error reason is the atom `'<kind>'` |
| VM, JIT | `VMError::Trap { kind }` |

## 2. Engines

`vm`, `jit`, `wasm`, `jvm`, `clr`, `beam`, `llvm`, `native`.  All eight run
the **same** module, `lang_aot::compile_source_to_iir(Language::Brainfuck, ..)`,
and there is no Brainfuck-specific path below it.  (The front end itself still
lowers through `lower_brainfuck_for_aot`; retiring that is #22864.)

Host services an engine needs (the Wasm imports, the VM and JIT builtins
`putchar`/`getchar`, the JVM `env.BFRuntime` class) are provided by the harness
with the same contracts `lang_matrix` uses.

**The end-of-input cells do not test the same thing in every column.**  The
`getchar` of the `vm`, `jit` and `jvm` columns is the harness's own and returns
0 at end of input, so their EOF cells test the harness's host contract, not the
engine: the front end's mapping of -1 to 0 is never reached there.  The
harness's Wasm `getchar` returns -1, so the `wasm` cells do exercise that
mapping.  That the input builtins disagree across engines is #23334; until it
is resolved, a passing EOF cell in `vm`, `jit` or `jvm` is no evidence about
the engine's own input builtin.

Simulator targets are out of scope until #23328 decides what they support.

## 3. The corpus

`code/packages/rust/lang-aot/tests/brainfuck_conformance/corpus/cases.json`.
It lives with the harness, as the other conformance corpora in this repository
do: the build tool selects a package's tests by the paths that changed inside
it, so a corpus elsewhere would not re-run them.

```json
{ "cases": [
  { "id": "bounds-write-left",
    "about": "one step left of the tape, then write",
    "source": ["<+."],
    "stdin_hex": "",
    "expect": { "ending": "trapped", "trap": "Trap.Bounds",
                "exit": "nonzero", "stdout_hex": "" } }
] }
```

* `source` is a list of pieces that are concatenated.  A piece is a string, or
  `[string, count]`, meaning the string repeated `count` times.
* `stdin_hex` and `stdout_hex` are lower-case hex, so every byte is exact.
* `expect.ending` is `returned` (with `exit: 0`), `trapped` (with `trap` and
  `exit: "nonzero"`) or `refused` (with `line`, `column` and `reason`, one of
  `unmatched-bracket`, `nesting-limit`; `line` and `column` are omitted for
  `nesting-limit`).

Every expectation is checked against a small reference interpreter in the test
(§1 as code, sharing nothing with the engines), so a wrong expectation is a
failing test and not a failing engine.

## 4. The harness

`lang-aot/tests/brainfuck_conformance.rs`, modelled on `nib_conformance`.
For each case that is not `refused` it runs all eight engines; a `refused` case
runs the front end only (column `frontend`), because every engine shares it.

A cell compares, exactly: the ending, the trap kind, the stdout **bytes** (no
trimming, no UTF-8 decoding) and the exit status (§1.2).  This is stricter
than `lang_matrix`, which compares lossy trimmed text (#23325).

Engine and toolchain failures are data, not test panics: a compile refusal, a
loader rejection, a crash or a timeout is an observed result.

The ledger is recorded on x86-64 Linux.  On any other host only the in-process
columns (`vm`, `jit`, `wasm`) are compared; the artifact columns are skips,
because their failure shapes are host-specific.  Otherwise, a missing
toolchain is the only skip.  It is printed as a `SKIP` line, classed
`not-run (tool missing: X)`, and left out of the comparison.
`BRAINFUCK_CONFORMANCE_REQUIRE_TOOLS` (comma-separated engine names, or `all`)
names engines that must not skip; `vm`, `jit` and `wasm` are always required,
and so is `native` on x86-64 Linux.  Off that host no artifact engine can be
required.

## 5. The ledger

`tests/brainfuck_conformance/ledger.json`, one class per cell.

| Class | Meaning |
|---|---|
| `pass` | every observable equals the expectation |
| `known-divergence` | it does not, and an issue says why (`issues`, plus what was `observed`).  For an unchecked native or LLVM access past the tape (#22958) `observed` says only that: the result is undefined, so its bytes are not ratcheted.  Only a run that returns, or dies on a signal in the run stage, is attributed to it; a timeout, harness panic or spawn failure is not |
| `unsupported: <reason>` | the back end refused the module with a **typed** capability refusal (`UnsupportedOps`); the reason is the refused op names |
| `interpreted-fallback` | JIT only: `main` did not run as compiled code, so this cell proves nothing about the JIT, whatever it printed (#22950).  `matches` records whether the interpreted result was right |
| `unfiled-divergence` | a divergence no attribution rule knows.  It is visible by name, so it is filed rather than absorbed: the check fails while the committed ledger holds one |

`interpreted-fallback` is never counted as a pass.  Attribution rules are a
table in the harness keyed on engine and on the observed failure, never on the
case id alone, so a new failure of another shape on the same cell does not
inherit an old issue.

### 5.1 Ratchet, in both directions

The default run re-runs every cell and fails if the result differs from the
committed ledger **at all**: a new failure is a regression, and a newly passing
cell is an unrecorded fix.  `BRAINFUCK_CONFORMANCE=gen` rewrites the ledger.
`gen` refuses to run with a tool missing.  There is no skip list.

## 6. Negative controls

A harness that cannot fail proves nothing.  The comparator takes the engine as
a parameter.  The test passes it sabotaged engines (the reference interpreter
with one deliberate fault switched on by a constructor option, never a patch)
and requires each to turn at least one cell red:

| Fault | What it imitates |
|---|---|
| saturating instead of wrapping cells | a wrong wrap |
| no tape bounds check | a missing `Trap.Bounds` |
| an extra trailing newline | a launcher that appends output |
| stdin decoded as UTF-8 | #23323 |

The unfaulted reference must leave every cell green.

## 7. What this supersedes

* **BF04** says `,` yields 0 at end of input and that out-of-range tape access
  raises.  Both stand.  Its `BrainfuckVM` and `tape_size` option are not an
  engine for this ledger (#22864).  Its "nesting is handled arbitrarily"
  framing is replaced by the limit in §1.1.
* **BF07** "V1 tape model" does not say what happens off the tape, and its risk
  register treats wrapping as an accident of `store_byte`.  §1.1 replaces both:
  off-tape access is `Trap.Bounds`, and wrapping is a stated rule.  BF07's
  stdout-buffering note is superseded by "output before a trap is flushed".
* **BEAM09** raw-byte input agrees with §1.1.
