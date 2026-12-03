# v8-test262

A parse-level test262 gate. The JavaScript engine it is meant to gate is **not
built yet**; today the gate judges only `javascript-parser`. It runs
[test262](https://github.com/tc39/test262), TC39's ECMAScript conformance
suite, and compares the results with a checked-in list that may only grow.

Spec: [`code/specs/V8C09-test262-runner.md`](../../../specs/V8C09-test262-runner.md).
Part of the V8C series ([V8C01](../../../specs/V8C01-overview.md)): a JavaScript
engine built from scratch on the LANG VM, for the Venture browser
([BR02](../../../specs/BR02-venture-completion-roadmap.md) P9).

## Where it fits

```text
javascript-lexer → javascript-parser → (V8C engine, not built yet) → LANG VM
                          ▲
                  v8-test262 measures this now (the parse level),
                  and the engine as it arrives (the run level)
```

The runner comes first on purpose: the engine is built against a gate, and the
gate's first level needs only the parser that already exists.

## Levels

| level | judges | status |
|---|---|---|
| `parse` | parse-negative tests must be rejected; everything else (and its harness includes) must be accepted | implemented |
| `run` | the program runs on the engine | with the engine (V8C phase P1) |
| `module` | module tests and resolution-phase negatives | later |

A result the current level cannot judge is a **skip** with a reason, never a
pass. Nothing in the runner looks at a test's path or text to decide its
outcome.

## Usage

```sh
# test262 at the pinned revision (see TEST262_REVISION)
git clone https://github.com/tc39/test262 /tmp/test262
git -C /tmp/test262 checkout "$(cat TEST262_REVISION)"

cargo run -p coding-adventures-v8-test262 -- --test262 /tmp/test262
cargo run -p coding-adventures-v8-test262 -- --test262 /tmp/test262 language/expressions
cargo run -p coding-adventures-v8-test262 -- --test262 /tmp/test262 --json
cargo run -p coding-adventures-v8-test262 -- --test262 /tmp/test262 --update   # only adds
```

Exit status is 0 with no regressions, 1 when a listed test stops passing, and
2 for a usage or input problem (including a checkout at another revision;
`--allow-revision-mismatch` overrides that for exploration).

## Files

- `TEST262_REVISION`: the test262 commit the lists are measured at. Moving it
  is its own change, together with the list updates it causes.
- `expected/parse.txt`: result ids that pass at the parse level, sorted, one
  per line (`language/expressions/…/x.js#strict`).
- `tests/fixtures/`: small hand-written files in test262's format for the
  runner's own tests. No test262 file is copied here.

## Current parse result

At test262 `7ab7faf`, **83,741 of 102,955** results pass at the parse level
(`expected/parse.txt` lists 83,741 ids; module-goal tests are skipped). The first
run on 2026-09-25 passed 69,017 (67%); the parser has since gained early errors
(see `CHANGELOG.md`). No `run`-level result exists because there is no engine.

The first run's gaps, kept for context: the biggest gaps are the grammar parser's missing
early errors and Script/Module goals, in `language/expressions` and
`language/statements`, then newer syntax such as `Temporal` and `RegExp`
features. CI (`v8-test262.yml`) fails if any listed result stops passing.

## Why the first parse run showed that

`javascript-parser` is grammar-driven: it has no separate Script and Module
goals, and it does not implement the specification's early errors (duplicate
`let` bindings, `break` outside a loop, strict-mode restrictions). Many
parse-negative tests are early errors, so the first list will be far from
complete. That gap is the next parser work, measured here.
