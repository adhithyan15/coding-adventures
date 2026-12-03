---
title: When a spec test suite beats nearly 500 unit tests
date: 2026-12-17
excerpt: Our WebAssembly crates had 498 unit tests. The official spec testsuite then led us to three interpreter bugs that none of them had caught. Here is what the numbers were and what we changed.
---

# When a spec test suite beats nearly 500 unit tests

> **How this post was written.** AI coding agents drafted this post from the repository's own history: its commits, pull requests, specs and lessons. Its figures cite pull requests or reproducible commands. Adhithya Rajasekaran reviewed and approved it for publication.

Our WebAssembly interpreter (`wasm-execution`, with `wasm-runtime` around
it) had a healthy-looking test suite. Then we pointed the official
WebAssembly spec testsuite at it, and it led us to three
correctness bugs that the unit tests had never shown us. This post is about
that episode (PR #11366), how many unit tests there really were,
and the smaller echoes of the same pattern elsewhere in the repository.

## How many unit tests was it, really?

The working title said 500. We measured instead of trusting it. The parent
of the PR's merge commit is `bcc9d6def6`. At that commit, counting `#[test]`
attributes across every Rust crate whose directory starts with `wasm-`:

```sh
git grep -h -c '#\[test\]' bcc9d6def6 -- 'code/packages/rust/wasm-*' \
  | awk '{s+=$1} END{print s}'
# 498
```

So 498, across eleven crates: close to 500 but not 500, which is why the
title says "nearly". Two caveats. First, that is every `wasm-*` crate,
including the LEB128 codec, the type definitions and a four-test simulator. The three crates #11366
touched (`wasm-execution`, `wasm-runtime`, `wasm-conformance`) held 247 of
them. Second, a count of `#[test]` attributes is not a count of
independent behaviours; it says nothing about which ones matter. We use it
only to show the suite was not thin.

## What the spec testsuite did

Two PRs merged earlier the same day had built the means to ask the question. PR
#11132 vendored 48 `.wast` files from the official `WebAssembly/testsuite`
repository, pinned at commit `28864811cf03` and re-fetchable by script. PR
#11146 added the `wasm-conformance` crate, which runs them and grades each
directive. That crate's README gives the reason for the whole effort: every
earlier claim about the interpreter's coverage ("the complete WASM
instruction set", "~182 instruction handlers") "was self-reported by the
crate's own doc comments, never independently verified".

The first baseline, in PR #11146's description, was `assert_return`
11518 of 12238 (94.1%), measured on the 32 of 48 files that parsed. Running
the real corpus also found five bugs in the WAT parser, which had its own
hand-written unit tests. Before #11146 merged, one of its own commits
(`56aecdd46d`) fixed three float bugs in `wasm-execution` that the baseline
had exposed; its message says the `min`/`max` NaN fix alone moved
`assert_return` from 94.1% to 98.3%.

By the time #11366 started, the committed baseline stood at
12,030 of 12,238 passing `assert_return` directives (`git show
bcc9d6def6:code/packages/rust/wasm-conformance/tests/fixtures/testsuite-status.json`),
with 208 failures (the one PR in between, #11346, had traded two passes for
a call-depth guard). The PR's own description called them "real failures, not
opcode-coverage gaps": the interpreter got wrong results, including spurious
traps, for programs it claimed to support. Reading the failures led to three root causes.

**A function body is an implicit outer block.** In WebAssembly a bare
top-level `(br 0)` means "return". The interpreter had no label on its label
stack to resolve it against, so it trapped with "branch target N out of
range". The fix pushes an implicit label at call entry, and it had to be
applied in two separate call-entry code paths, because the crate had two
independent dispatch loops.

**`call_indirect` checked the wrong index space.** The instruction's
immediate indexes the module's type section. The interpreter compared the
callee against a table indexed by function number. The crate's changelog counts "~40 hand-built
single/few-function unit-test modules". We think, but have not proved, that in tiny
modules the two index spaces happen to agree, which would explain why they
never showed it. The real corpus, with
many functions sharing types, hit it "across dozens of real testsuite
cases".

**A trap erased the instance.** `wasm-runtime`'s `call_engine` used `?` to
return early on a trap, before writing the engine's memory, tables and host
functions back onto the long-lived instance. The first trap, including an
intentional `assert_trap`, silently broke every later call on that
instance.

The PR's security review then found the same pattern one layer inward:
`WasmExecutionEngine::call_function` also moved its host-function table out
of the engine and skipped restoring it on a trap. Because `wasm-runtime`
wires its WASI imports through that field, any instance that trapped once
would have lost all of them. That was fixed in the same PR, and the review's
second round found no third occurrence.

The result: `assert_return` went from 12030 of 12238 to 12169 of 12238
(98.3% to 99.4%), closing 139 of the 208 failures. This is not a clean
story. 69 failures remained, and the PR description lists four new backlog items
(WASM11 to WASM14) for the distinct bugs it had found but not fixed.

## What the unit tests were and were not

The PR added 211 lines of regression tests for the execution crate and 74 for
the runtime (`wasm07_regression.rs` in each). The PR's test plan reports the first two test results moving from 173 to
178 and from 32 to 34. So the unit suite did grow, and each of the seven new
tests is named after one of the bugs. That is the point we want to be careful about: these tests exist
because the corpus found the bugs first. None of the 498 had caught them.

We do not claim the unit tests were bad. They checked what their authors
imagined. The spec testsuite checks what the specification authors imagined,
which is a different and, for a conformance claim, more relevant set. The
two do not substitute for each other. The unit tests also localise a failure far
better than "a directive in `func.wast` returned the wrong value".

## The same pattern, elsewhere in the repository

The lessons directory records several smaller versions of this episode.

- **A normaliser that agreed with us.** In `html-lexer`, the script that
  converts upstream html5lib tests rewrote four expectations to match the
  lexer's output. The conformance suite passed. The defect surfaced
  only as 31 failures in `html-tree-builder`. The lesson
  (`a-fixture-normalizer-must-not-rewrite-upstream-expectations-to-match-current-out`,
  added with #16056) is that a normaliser may change names and formats,
  never outcomes.
- **A pass list that was right for the wrong reason.** A test262 case sat on
  the JavaScript parse gate's expected list although the lexer did not
  support the feature; it "passed" because of a misparse. The fix, #17914,
  went into the lexer (lesson
  `a-test262-pass-list-can-hold-tests-that-pass-only-because-the`).
- **A gate that counted what we stopped rejecting.** After #19068 taught the
  JavaScript grammar to parse object-method shorthand and async functions,
  the test262 gate reported 264 regressions. Most (245) were negative tests
  that had "passed" only because the old grammar refused that syntax outright. The fix,
  #19103, added the missing early errors. The lesson
  (`a-parser-change-that-accepts-more-syntax-must-ship-its-early-errors`)
  also records that the gate was not a required check, and four PRs merged
  over it.

The last two show the same fact from the opposite side: an external corpus
is only worth what its pass list honestly records. A list that can be
satisfied accidentally is another kind of self-report.

## What the repository does now

As of `aa4440111d` on main:

- The vendored corpus has grown from 48 to 257 files in the committed
  baseline (`testsuite-status.json`). The corpus `NOTICE` and
  `fetch_testsuite.py` still name a single pinned upstream commit.
- That file's aggregate records 52,600 `assert_return` passes and 0 failures,
  with 164 marked `not_yet_supported`, plus 2,642 `assert_invalid` and 1,828
  `assert_malformed` passes. The `not_yet_supported` buckets are real: 120
  and 112 respectively for those two kinds. "Zero failures" means zero graded
  failures, not full coverage.
- One data-driven test, `tests/testsuite_conformance.rs`, fails on any drift
  from the baseline, in either direction. An improvement has to be a
  reviewed commit that regenerates the file.
- The same `git grep` count gives 2,153 `#[test]` attributes across the
  `wasm-*` crates on main now, against 498 then. The unit suite did not stop growing.

In the status vocabulary we are publishing (PF00 section 2.1), the planned
label for `wasm-runtime` is Prototype with the Conformance badge, which means checked against an external corpus. That
is as far as the evidence goes. It is not Kernel-checked, and nothing here
says it is as complete as a production engine. The `wasm-conformance` README describes that crate as Phase A of a
wasmtime-parity arc; the baseline's `not_yet_supported` rows are part of
what that would still need.

## How to check any of this yourself

```sh
git show d331f19859 --stat
cargo test -p wasm-conformance
cargo run --bin wasm_conformance_report -p wasm-conformance
```

The first shows the merge commit of #11366. The second is the drift gate.
The third prints the live pass rates, directive kind by directive kind.
