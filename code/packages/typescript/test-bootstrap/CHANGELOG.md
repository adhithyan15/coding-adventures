# Changelog

## Unreleased

- **Behaviour change:** `Suite.run` no longer writes to the console. Pass a `report` (`HostReport`: `info`, `problem`) or read `Summary.tapOutput`; the CLI passes one, and its TAP is byte-identical. New `src/host-ports.ts` and `tests/host-free.test.ts`, which keeps `src/` free of `console`, `process`, `fs` and `child_process`.
- The `never-pass` mode is now injected by the preload `--import @coding-adventures/test-bootstrap/never-pass` (new `src/never-pass.ts`), once per process. `TF_SABOTAGE` is no longer read or set, and the capability declaration for it is gone.
- `never-pass` review fixes. Each test now states positively that its own body asserted (`tf-never-pass: asserted "<name>"`), never for `todo`/`skip`, and not for subtest or subtest-hook assertions. Callback-style tests that throw before `done` are reported; U+2028/U+2029 are escaped in names. `NEVER_PASS` and `NEVER_PASS_MESSAGE` are no longer exported and the `./sabotage` subpath is closed.
- KILN22 slice 1a (P19): `never-pass` sabotage mode. Under `never-pass` every `expect` matcher, `expect.fail`, `expectCallOrder`, `assertProperty` and `Ctx.deepEqual`/`errorIs` fails; a test that reaches no assertion stays `ok` and is named in a `tf-never-pass: no-assertion` TAP diagnostic. Assertions in hooks and `describe` bodies keep their real verdict. Normal mode is unchanged. New `src/sabotage.ts`, `tests/never-pass.test.ts` (with mutation negative controls) and specimen suites under `tests/fixtures/never-pass/`, added to `package.json`, `BUILD` and `BUILD_windows`.
- Fixed: the CLI accepted `--sabotage` with test files and ran them unsabotaged, exit 0. `never-pass` now reaches them; other modes with files are a usage error (exit 2).
- CI-S16 R5: the public objects are now `Object.freeze`d after construction, so patching them throws `TypeError` at the patch site instead of breaking consumers later: `Expectation` and `Expectation.prototype`, `expect`, `asymmetric`, `AsymmetricMatcher` and every matcher subclass (constructor and prototype), `vi`, `AssertionError`, `Ctx`, `Suite` and `LBool`. Per-call `fn()`/`spyOn()` mocks stay mutable. Add missing matchers to test-bootstrap or write standalone helpers. New `tests/frozen.test.ts` (negative controls for each patch shape plus positive controls), added to `package.json`, `BUILD` and `BUILD_windows`.
- Vitest/Jest parity (TF01a section 8): new matchers `toMatch`, `toMatchObject`, `toContainEqual`, `toHaveProperty`, `toBeTypeOf`, `toThrowError`, `toThrow(Error | asymmetric)`, `.resolves`/`.rejects`, mock-call matchers and `toHaveBeenCalledBefore`; asymmetric matchers (`expect.any/anything/objectContaining/arrayContaining/stringContaining/stringMatching`) and `expect.fail`; `it/test/describe` `.each` (array, object and template tables), `.skipIf`/`.runIf` (reported as skipped) and a timeout argument; `fn()`/`spyOn()` with the full `mock*` API, `mock.invocationCallOrder` and `expectCallOrder`; a `vi` namespace limited to call recording. `Set` equality in `toEqual` is now order-insensitive. Deliberately absent: module mocking, global stubbing and fake timers (inject interfaces instead). New `tests/parity.test.ts` (negative control for every matcher), `src/equality.ts`, `src/mock.ts`, `src/each.ts`.
- TS-TB-TYPE: Fixed constructor parameter contravariance in `Expectation.toThrow` and `Expectation.toBeInstanceOf` (`src/matchers.ts`, re-exported via `src/index.ts`) by replacing `new (...args: unknown[]) => ...` with `Constructor<T = unknown> = abstract new (...args: never[]) => T`, so built-in (`RangeError`, `TypeError`), zero-arg, abstract, and custom typed-argument constructors type-check cleanly under `strict: true`. Added strict type-checked unit tests in `tests/matchers.test.ts`.
- Added a strict, no-emit consumer type fixture to both platform BUILD files. Runtime strip-types tests do not type-check constructor call sites; the fixture verifies accepted constructor variants and rejects non-Error `toThrow` arguments and non-constructible `toBeInstanceOf` values.
- ADL-001a (VER33 4.9): a `profile NAME` clause in a document header is refused by name (`UnsupportedProfile`, still W0001) instead of failing as a generic unexpected token; this compiler implements the v0 pure profile only. The syntax-corpus test now counts 61 cases and expects that refusal for the profile-header cases.
- AF-04c1: `fuzzTarget` validates bounded options and snapshots initial corpus input before callbacks using the captured array length, intrinsic typed-array byte lengths, and a fixed-size copy. Each returned status is read once; crash frame details are copied before retention. It clips each mutation-energy batch to the remaining budget and adds separate triage/mutation counts for returned pass, crash, timeout, and OOM outcomes. Cross-phase retained crash signatures deduplicate with hit counts, empty/fallback and zero-mutation runs cannot be called clean, and target exceptions still propagate. The report limits retained corpus/crash detail. This does not add a timeout/OOM watchdog or native/source coverage proof; the duplicate `typescript/fuzz` package is unchanged.
- WD-HARN1c: the `--sabotage always-pass` negative control in `BUILD` and `BUILD_windows` now runs through the shared checker `code/scripts/warrant_negctl.py -- node bin/cli.mjs --sabotage always-pass` (no shell, so no `grep`/`findstr` dependence): it requires a non-zero exit, one TAP plan `1..N`, points numbered `1..N`, a real `not ok` and no `Bail out!`, and prints the captured output on failure. Both BUILD files declare `# needs-toolchain: python`.
- Fixed `BUILD_windows`: the sabotage check was `findstr /b "not ok "`, which `findstr` reads as the two alternatives `not` and `ok`, so any passing `ok N` line satisfied it and the negative control passed vacuously. It is now the literal match `findstr /B /C:"not ok "` (WD-HARN1c).
- Fixed the canonical `ct-compare.warrant` tests, which asserted 1 claim and 13 results; the spec now has 9 claims (VER-P030), so they expect 9 claims and 21 results (12 examples + 9 claims).
- Raised the claim-refinement rejection-sampling cap in `src/warrant.ts` from 100 to 1000 attempts: `len(a) == len(b)` over two independent `Bytes` binders is accepted ~1 time in 33, so `select_picks` failed deterministically with "Generator filter exhausted". Mirrors the same fix in `warrant-compiler`.

## 0.5.0 (2026-11-08)

- Level 3 CDCL SAT Solver & Tseitin Bit-Blaster (VER09 / VER09a).
- Conflict-Driven Clause Learning (CDCL) solver core with integer variables and literals (`Var`, `Lit`, MiniSat convention).
- Two-watched-literals (2WL) unit propagation engine with blocker literal caching.
- 1-UIP conflict analysis, learned clause recording, and non-chronological backjumping.
- VSIDS variable decision heuristic with activity decays and phase saving.
- Luby restart schedule and learned-clause database reduction.
- Incremental solving under assumptions (`solveWithAssumptions`) and failed-assumption core extraction.
- Hostile input protection: conflict budget (`maxConflicts`) and propagation step budget (`maxSteps`).
- Tseitin transformation and bit-blaster (`CnfBuilder`): logical gates (`AND`, `OR`, `XOR`, `ITE`, `NOT`, `EQUIV`), 1-bit full adders, and multi-bit ripple-carry adders.
- DIMACS CNF reader (`parseDimacs`) and writer (`writeDimacs`).
- Zero third-party npm runtime dependencies (`"dependencies": {}`).

- Level 1 Warrant Compiler & Claim Verifier (VER04g).
- Bounded lexer & layout analyzer: comment stripping, indentation and layout capture (`INDENT`/`DEDENT`), hex byte literals `b"..."`, number suffixes.
- Recursive-descent guarded parser: modules, nominal error types, mathematical reference models, operation contracts, input contracts (`hostile`, `rejects ... with ...`, `ensures`), and resource bounds.
- Pure ground model evaluator: bounded call depth (<= 64) and work steps.
- Test suite compilation: executes ground `example`s as Level 1 unit tests and universal `claim`s (`forall`) as Level 2 property-based tests via `assertProperty` and `Gen`.
- Full execution and validation of canonical `code/specs/ct-compare.warrant` (11 examples, 1 claim, input rejection, freshness checks).

## 0.3.0 (2026-11-08)

- Level 2 Coverage-Guided Fuzzing Engine (VER06 / VER06b).
- Closed mutator algebra: `bitFlip`, `byteFlip`, `byteArithmetic`, `boundaryInsert`, `blockDelete`, `blockInsert`, `blockDuplicate`, `splice`, and compound `mutateSequence`.
- 65,536-bit (8,192-byte) coverage bitmap interface (`CoverageBitmap`, `corpusAdmit`).
- Power schedule energy allocation favoring short inputs with high novel edge discovery.
- Crash deduplication with normalized FNV-1a 64-bit signature hashing (`crashSignature`, `isDuplicateCrash`).
- Crashing input minimization (`minimizeCrashingInput`) via recursive block deletion and byte zeroing.
- Closed failure vocabulary enforcement (`fuzz-crash`, `fuzz-timeout`, `fuzz-oom`, `fuzz-leak`, `fuzz-panic`, `isFuzzFailureId`).
- Privacy-preserving TAP reporting (`formatTapFailure`) strictly redacting raw payload bytes.
- Full validation of canonical `fuzz-v1` conformance corpus (25 cases in `cases.tfv` / `cases.json`).

## 0.2.0 (2026-11-08)

- Level 2 Property-Based Testing (PBT) engine (VER05 / VER05a).
- Generator combinator algebra (`Gen<T>`): primitive generators (`bool`, `u8`, `u64`, `integer`, `bytes`), combinators (`map`, `filter`, `list`, `oneOf`).
- Integrated shrinking protocol (`shrinkInt`, `shrinkList`, `shrinkBytes`) preserving type refinements and invariant boundaries.
- Deterministic SplitMix64 pseudo-random generation with isolated sub-seed derivation.
- Full validation of canonical `pbt-v1` conformance corpus (25 cases in `cases.tfv` / `cases.json`).
- Closed failure vocabulary reporting (`property-counterexample`, `property-exhausted`, `property-timeout`, `property-panic`).
- High-level property assertion API (`assertProperty`, `checkProperty`).

## 0.1.0 (2026-11-08)

- Initial release of `@coding-adventures/test-bootstrap`.
- Strict TFV v1 parser and validator (TF01 §2).
- Pure deep equality algorithm matching TF01 §3.1 (int/bigint, canonical f64 NaN, -0 !== +0, bytes, text, list, map).
- Deterministic SplitMix64 pseudo-random generator, FNV-1a 64 test-id hashing, Fisher-Yates array shuffling, and isolated sub-seeds (TF01 §5).
- TAP version 14 test reporter and failure-detecting sabotage mode (TF01 §6).
- Ergonomic Level 1 matchers (`describe`, `it`, `test`, `expect`, `beforeEach`, `afterEach`) over Node 22 native `node:test`.
- Declarative CLI test runner powered by internal `@coding-adventures/cli-builder` (`testBootstrapCliSpec`, TF01b).
- Multi-target execution: self-corpus runner, native test file execution, `--seed`, `--sabotage`, `--filter`, `--reporter`, and fail-closed exit codes.
- Zero external runtime dependencies.
