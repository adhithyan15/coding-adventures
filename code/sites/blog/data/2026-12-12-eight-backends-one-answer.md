---
title: Eight backends, one answer
date: 2026-12-12
excerpt: One shared IR, fifteen language frontends and eight ways to execute it. The execution matrix asserts that every declared cell gives the known answer, and the bugs it caught are more instructive than its size.
---

# Eight backends, one answer

> **How this post was written.** AI coding agents drafted this post from the repository's own history: its commits, pull requests, specs and lessons. Its figures cite pull requests or reproducible commands. Adhithya Rajasekaran reviewed and approved it for publication.

We have a shared intermediate representation, IIR, and a growing set of language frontends that lower to it. The claim worth testing is that the same IIR program, run through very different execution engines, produces the same observable behaviour. This post covers the harness that checks it, the bugs it found, and where its green cells mean less than they appear to. Counts below are as of `94390dfc82` on main unless stated.

## Which eight

The harness is `code/packages/rust/lang-aot/tests/lang_matrix.rs`. Its `Backend` enum has exactly eight variants, and a constant `EVERY_COLUMN` lists all of them:

| Column | What runs |
|---|---|
| NativeAot | IIR to a host object, system linker, run |
| Llvm | textual `.ll`, real `clang`, run |
| Wasm | wasm bytes in the in-process `wasm-runtime` |
| Jvm | class file, real `java` |
| Clr | textual `.il`, real `ilasm`, real `dotnet` |
| Beam | BEAM bytecode, real `erl` |
| Vm | the generic register VM (`vm-core`) interpreting IIR directly |
| Jit | the generic JIT (`jit-core`) over the same IIR |

So: eight, with two caveats. First, one of the eight, BEAM, is opt-in per row, and the repository's own coverage document calls the baseline "seven standard columns" with BEAM added for rows proven on real `erl` (`code/specs/LANG-VM-FEATURE-COVERAGE.md`). Second, a different table in `op_check.rs` has nine entries, because it splits native into x86-64 and AArch64. That table drives compile-time refusals, not execution, and a host runs only one native target.

Fifteen `Language` variants feed this: Twig, Nib, Brainfuck, Dartmouth BASIC, Oct, MacroOct, McCarthy Lisp, ALGOL 60, FLOW-MATIC, COBOL-60, Perl, Ruby, Python, JavaScript and Macsyma (`lang-aot/src/lib.rs`). McCarthy Lisp and Macsyma have their own capstone test files rather than rows in the shared corpus.

## What a row is, and what a cell is

A row is a `Prog`: a language, a source string, an expected result, and a list of backends the row is *declared* to run on. A cell is one (row, backend) pair. The expected result is one of an exit code, trimmed stdout, a trap, or "this stdout, then this trap kind". The aggregate test `matrix_every_proven_cell_agrees` runs every declared cell and asserts the result.

Two rules matter more than the size of the grid.

**A cell counts only when it runs.** The declaration is the coverage unit, not the language name. A row lists only backends someone has actually executed it on. Twig's `(if (< -8 100) 1 2)` rows, for instance, list six columns and not CLR or BEAM, with a source comment saying those were not run where the rows were added.

**A missing tool is a skip, a present tool that fails is a failure.** The runner returns "none" when a toolchain is absent and the sweep counts a skip. The sibling test `proven_columns_do_not_silently_skip` then requires that when `clang`, `java`, `erl`, or `dotnet` with `ilasm` is present, every row tagged for that column runs, and that the in-process WASM, VM and JIT columns always run. Its own comment explains why BEAM needed an independent floor: the gate for `erl` ends in `.unwrap_or(false)`, so a transient spawn failure could otherwise turn every BEAM cell into a skip.

A third guard keeps the documentation honest. `feature_coverage_doc_counts_match_programs_source` pins, for each non-ALGOL language, how many rows and cells the source declares. The pinned figures sum to 496 rows and 3,787 declared cells (computed from the test's table at `94390dfc82`). ALGOL 60 is deliberately not pinned: a separate campaign is adding rows, and pinning would make every ALGOL PR edit a shared document.

## How it started

PR #5403 was the specs-first kickoff, merged 2026-06-11. It set the goal as bringing six frontends up to the cross-backend bar McCarthy Lisp already met, on every backend except BEAM, "verified by running". It called the work mostly verification, since each frontend already lowered to IIR, and flagged two wiring gaps: the JIT was McCarthy-only, and the I/O languages needed stdout capture. BEAM was excluded on the grounds that its immutable-term model did not fit imperative state. BEAM later joined as the eighth column for the rows it can take, and it refuses some IIR ops at validation instead of approximating them.

## What the disagreements caught

**A green that proved nothing (PR #5899, 2026-06-16).** While wiring Nib's `u8` wrap, the plan was to prove `200u8 + 100u8 = 44` across backends. The PR records that this proof was a false positive: the harness compares exit codes, exit codes are masked to 8 bits, and `300 & 0xFF` is 44 whether or not any backend masks. A real proof needed the value at full width. The same PR found that the Nib type-hint lookup was a silent no-op, and that the JVM and CLR mask legs had only been tested structurally. The author discarded the frontend change and wrote a lesson instead.

**A backend model that was wrong on one engine (PR #5956, 2026-06-16).** The JVM backend had been moved to a 64-bit register model for narrow unsigned types, by analogy with WASM. But scalar programs reach the JVM backend after a pass that narrows `i64` to `i32`, which left the narrow op as `long` over `int` operands: unverifiable bytecode that real `java` rejected. The unit tests bypassed that pass, so they passed. The fix reverted to an int model and added a regression test on the post-narrowing shape, and the PR reports `44` from real `java`. The PR also says WASM legitimately keeps its i64 model, so "one IR" does not mean one representation per backend.

**Float negation that looked right twice (PR #18184, merged 2026-10-25).** On both native backends, negating a real was lowered as an integer two's-complement negate of the raw IEEE bits. `LET X = 2.5` then `PRINT -X` printed `-1.75`. The matrix row meant to prove the op was `PRINT ABS(-42)`, which negates twice, and a two's-complement negate undoes itself, so the wrong encoding round-tripped to the right answer. The fix flips only the sign bit, and the new row negates once. The lesson file `a-matrix-row-whose-operation-is-its-own-inverse-cannot-detect-an.md` states the rule: choose inputs a wrong encoding cannot pass through unchanged.

**A fixed `max_stack` and an ABI limit (PR #17796, merged 2026-10-20).** Two real backend bugs kept the ALGOL part of the matrix out of CI. The JVM backend declared `max_stack = 8`, and captured 3-D and 4-D `real` arrays overflowed it with `VerifyError: Stack size too large`. The x86-64 backend refused any call with more than six arguments, and a captured 4-D array formal needs eight. The PR measures `max_stack` from the emitted bytecode and implements stack-passed arguments, and its security review also found a missing arity check in `twig-aot`. The PR reports a full `lang_matrix` run at 499 of 499 tests passing with the fix, against 493 passed and 8 failed on main.

**Every backend trapped differently (PR #18365, merged 2026-10-27).** A real-to-integer narrowing that fails (NaN, infinity, out of range) used to fail in whatever way each backend preferred: a custom VM error, a bare illegal instruction, `@llvm.trap`, WASM's unnamed trap, an `ArithmeticException`, an `OverflowException`, and on BEAM an unchecked bignum. After the PR every backend raises the typed trap `Trap.ConvRange`, and the matrix's trap rows check both the output before the trap and the kind.

**A register shuffle on one backend (BEAM).** The BEAM lowering emitted call-argument moves in argument order, which clobbers a source register that sits in an earlier argument's slot. Python float printing produced the first IIR to hit it, and `print(1.5)` wrote `.5`. It first showed in the macOS BEAM matrix cell of PR #18400, one PR in a stacked series, because hosts without `erl` skip that column. The fix sequences the moves as a parallel move, and a model test runs all 625 ways of passing four arguments from five registers. #18400 itself was closed unmerged; the fix reached main inside the squash of the stack, `81dbd44a99` (PR #18412), as the lesson `a-register-backend-s-call-argument-moves-are-a-parallel-move-and.md` records.

**A signed compare on one engine (issue #18483, PR #18489, merged 2026-10-29).** On the native column, `(if (< -8 100) 1 2)` exited 2 where the VM said 1. The issue blamed a `u64` comparison. Dumping the compiled IR showed otherwise: the comparison was hinted with its result type, so the op became `cmp_lt_bool`, which the x86-64 and AArch64 backends read as unsigned. The fix retypes it `i64`. The issue notes that a wrong branch could reach a dead `(car 7)`, so this was a potential memory-safety bug, not only a wrong answer. Each added row takes the other branch under an unsigned compare.

## Where the cells are weaker than they look

- **The oracle is a hand-written expectation, not agreement between backends.** `assert_cell` compares each backend to the row's expected value. For Perl, Ruby, Python and JavaScript there are extra tests that re-check the expectations against the host interpreter, and four seeded differential tests compare engines to each other (160 random Nib `u8` programs, and 160, 120 and 120 random Dartmouth BASIC programs; the VM is the reference, WASM and JIT run every program, and native, LLVM and CLR every tenth or fifteenth). But most of the grid is "matches the author's expectation".
- **The JIT column often tests the interpreter.** A lesson records that `execute_with_jit` compiles only fully typed functions, and a function that prints counts as partially typed, so it falls back to the VM. The matrix's JIT column drives printing programs this way, so those green cells prove the interpreter fallback. The conformance suite now asserts compilation explicitly. The matrix runner fix is tracked as VM-078d in `LANG-VM-NON-ALGOL-BACKLOG.md`.
- **The matrix trims stdout.** A lesson records that a row whose evidence is a leading or trailing empty line cannot see it, so such cases now put the empty line between other output.
- **A filter that matches nothing passes silently.** `lang-aot/BUILD` runs name-filtered invocations of `lang_matrix`, and a lesson records two cases where a test matched no filter, one from the start and one after a rename, and so did not run in CI. The BUILD now includes `build_filter_inventory_matches_intended_test_set`, which checks the filters against the compiled test list.
- **The full target is not run as one plain command.** Since #17796, `lang-aot/BUILD` runs the whole-corpus `matrix_every_proven_cell_agrees` aggregate, including ALGOL rows, but the unfiltered `cargo test --test lang_matrix` is not what CI runs; `LANG-PLATFORM-MATRIX.md` keeps putting it in normal CI as open item VM-025. We have not run the matrix ourselves for this post.

An earlier step, PR #14317 (merged 2026-09-05), added the non-ALGOL aggregate to normal CI. Its description reports a Windows run of 163 programs and 1,161 executed backend cells with zero skips, in 351.52 seconds, and says no backend was removed to get that result. That figure predates today's corpus.

## Status

We label this Tested and Cross-backend. It is not a proof: nothing here is machine-checked, and a cell is evidence about a specific program on a specific host with the tools that host had.

## What we would repeat

1. Declare coverage per cell and fail when a present tool refuses to run it.
2. Give every optional column its own floor test.
3. Check an operation once, on an asymmetric input.
4. Where a column has a fallback tier, assert which tier ran.
