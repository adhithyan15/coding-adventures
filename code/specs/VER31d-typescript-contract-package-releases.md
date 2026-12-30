# VER31d — Releasing TypeScript packages as Warrant contract and implementation pairs

| | |
|---|---|
| **Status** | The owner approved r2 and answered Q1–Q4 in §8. This revision records the contracts-only rule and clarifies how the TypeScript lane supplies evidence to the existing qualification boundary. The gate and workflow changes are implementation work in §6. |
| **Amends** | [VER31](VER31-tiered-release-standard.md) §5 (F2, F5, F8, F13) and §6.2 (lane packages); proposes how REPO01 step 1d is met. |
| **Adopts** | [VER37](VER37-contract-packages-shattering-test-kits-and-action-rebuilds.md) (contract packages, test kits, composers) as the shape of every published TypeScript package. |
| **Extends** | [VER08b](VER08b-runtime-capability-conformance.md) §12 with a live TypeScript/Node lane. |
| **First packages** | `typescript/directed-graph`, `typescript/state-machine`, `typescript/cli-builder`, `typescript/test-bootstrap`. |
| **Leaves for later** | The per-package publisher and release repository design in [VER31e](https://github.com/adhithyan15/coding-adventures/blob/90ab854aad1aceb5d50e53f10d3086fc1eaab09a/code/specs/VER31e-per-package-release-repositories.md), requested in Q4. |

The key words MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119.

## 1. Why

No package has ever been published from this repository. On 2026-12-26 the release gate
(`code/scripts/release_gate.py check --dry-run`) refused all four packages above at its first
check, `LANE`, before any test ran: VER31 §6.2 releases a non-Rust package only as a *lane* of a
Rust package's assurance report, and none of their Rust twins has one. Separately, floor check F13
(VER35d) reports `not-run` for every package in every language, because the independent capability
qualifier has not been built, so nothing at all can be published today.

The owner's direction, 2026-12-26, in order:

1. "get all these packages unlocked and published before you come to doc-shard", starting with
   the CLI builder and what it depends on, and the test library.
2. "We can definitely drop the requirement that we can have TypeScript released without having to
   release Rust one." (Read with its intent: a TypeScript package need not wait for a Rust release.)
3. "We definitely need property tests, fuzz tests, injected fault tests and also SAT solving tests
   if we can. And line and branch coverage should be more then 95%."
4. "split the package into two. One contracts package. One implementation package. And we can
   publish both. This is the idea behind making Warrant the basis for all of this."
5. "we definitely should build that checker that runs a test program or cli version of the program
   inside a capability restricted sandbox and then record and make sure that we do not have
   anything going that is not expected to be there".
6. Earlier (REPO01): "nothing leaves or gets published from this repo without exhaustive
   validation", and "when we go to publish, the sources have to be inlined ... compromising one
   package cannot compromise everything that depends on it."

## 2. Where the four packages stand (measured 2026-12-26, `origin/main` `ef777a0e55`)

| | directed-graph | state-machine | cli-builder | test-bootstrap |
|---|---|---|---|---|
| Warrant contract | `contracts/directed-graph` | `contracts/state-machine` | `contracts/cli-builder` | `specs/test-bootstrap.warrant` |
| Contract defects found | 12, all fixed (#22602); S1–S15 open (no limits, names unchecked, insertion order, no `find_cycle`, names in errors) | 8 wrong answers fixed (#22669); limits and escaping (#22696); L3, L6, L8–L11, L13, U7 open | 14 of 20 fixed, S1–S6 fixed (#22692); D7, D11, D12, D15, D18, D19 open; #22691, #22976 | — |
| Tests (all pass) | 295 | 316 | 701 | 350, 3 skipped, 1 todo |
| Lines / branches, every source file gated at 95/95 | 100 / 100 | 100 / 100 | 99.91 / 99.09 | 26 files, each ≥ 95 |
| Hostile-input tests | yes | yes | yes | yes |
| Injected-fault tests | no host services | no host services | `pathKind` injected | sabotage suite |
| Property / fuzz / SAT tests | none | none | none | of its own engines only |
| npm-ready (`dist/`, `files`) | no | no | no | `dist/`, no `files` |
| Assurance report | none | none | none | none |

`test-bootstrap` already ships the engines this bar needs: `pbt.ts` (property testing), `fuzz.ts`
(coverage-guided fuzzing), `sat.ts` (a CDCL solver with DIMACS I/O, checked against brute force)
and `warrant.ts`.

## 3. The release shape: a contract and its implementations (VER37)

Every published TypeScript package is one of VER37's roles. For a contract `C`:

| Package | Published as | Holds |
|---|---|---|
| `C-contracts` | `@coding-adventures/C-contracts` | generated from `code/specs/contracts/C/C.warrant`: interfaces, branded refinements and guards, error codes, the factory interface |
| `C-test-kit` | `@coding-adventures/C-test-kit` (Q2) | generated: doubles that shatter unpromised behaviour, hostile and fuzz vectors, the conformance suite |
| `C-<variant>-implementation` | `@coding-adventures/C-<variant>-implementation` | hand-written; exports only its factory (VER37 D17) |
| `<x>-composition` | as needed | the only packages that import implementations and wire them |

Applied to the first packages:

- `directed-graph-contracts`, `directed-graph-test-kit`, `directed-graph-adjacency-implementation`
  (the current code, which stores adjacency maps).
- `state-machine-contracts`, `state-machine-test-kit`, `state-machine-<variant>-implementation`;
  it receives graphs through a `DirectedGraphFactory` parameter, never by importing an
  implementation (VER37 R4).
- `cli-builder-contracts`, `cli-builder-test-kit`, `cli-builder-<variant>-implementation`, which
  depends only on the directed-graph and state-machine contracts and is tested against their
  test kits' doubles; and `cli-builder-composition`, which wires the real implementations
  together for programs that just want a working parser.
- `test-bootstrap` is `test-support` (VER37 §2.2), not a contract role; it is published as one
  package and keeps its own argument parser, because the runner must not depend on what it tests.

A library with no command-line use, such as `directed-graph`, gets no CLI. Its runtime evidence
comes from its test program (§5).

**Pilot change.** The TypeScript release pilot is `directed-graph` (Q1).
It has no runtime dependencies or declared host capabilities, and both
`state-machine` and `cli-builder` depend on it. Reconcile the open S1–S15
implementation differences in §2 before accepting its conformance evidence.

### 3.1 Dependents see only contracts: a fix does not fan out

The owner, 2026-12-26: "One of the things we want to decouple is that changing one package fans out
change. Instead, I would love for each of the things that depend on the directed graph to only
depend on the contracts package. If we fix a bug in the implementation, no need to change all these
packages."

**At the §2 baseline.** 95 packages list `@coding-adventures/directed-graph` in `package.json`, so a one-line fix
in it rebuilds, re-tests and (once published) would re-release all of them. Only **7** import it in
their sources: `state-machine`, `cli-builder`, `tree`, `diagram-layout-graph`, `markov-chain`,
`spreadsheet-engine` and `todo-app`. The rest list it because BUILD files chain-install transitive
`file:` dependencies, mostly through `state-machine` (54 dependents) and `cli-builder` (11).

**The rule.** Every package that uses a graph, except a `*-composition` package, depends on
`directed-graph-contracts` only. It receives a `DirectedGraphFactory` (or the labeled one) as a
constructor or function parameter and never names an implementation (VER37 R4 and R6, which the
VER37 policy check enforces). The same holds one level up: a lexer that needs a DFA depends on
`state-machine-contracts` and receives a factory, not `state-machine`'s implementation.

**What then rebuilds.**

| Change | Rebuilds and re-releases |
|---|---|
| a fix inside `directed-graph-adjacency-implementation` | that package, its test program, and the `*-composition` packages that wire it in. No library. |
| a change to `directed-graph.warrant` that changes the generated contracts | every package that depends on the contracts. This is intended: the promise changed. A comment-only change regenerates nothing (VER37 §11). |

Published packages follow the same lines (§4.3, VER31e): a published library inlines the contracts
it types against and no implementation, so a fixed implementation reaches users through the
implementation's and compositions' own release repositories, without touching the libraries.

**Acceptance check.** A test in the build tool's conformance suite computes the affected set
(`affected_nodes`) for a change inside the implementation and requires it to equal {the
implementation, its test program, its compositions}. Its negative control adds a library that
imports the implementation directly and must make the test fail. The count of packages listing an
implementation in `package.json`, outside compositions, is ratcheted down and may never grow.

**Migration, in small pull requests** (after §6 step 4 exists). Each batch keeps the old API
working for its own dependents, so no batch forces a change on the 54 packages above it:

1. Keep the existing `directed-graph` API available while batches migrate.
   Put newly wired implementations in a `*-composition` package under VER37
   R6, and keep the existing implementation-edge count at or below its
   measured baseline until the migration removes the legacy package edges.
2. `state-machine`, `tree`, `cli-builder`: each takes a graph factory parameter, and gains a
   `*-composition` package that wires the adjacency implementation in and offers today's API, so
   their dependents switch by changing one import.
3. `diagram-layout-graph`, `markov-chain`, `spreadsheet-engine`: the same.
4. `todo-app` imports a composition.
5. The 54 + 11 + 1 transitive dependents of step 2 move, a few per pull request, from the hubs'
   implementations to their contracts or compositions; each move removes the chain-installed
   `directed-graph` line from that package's BUILD and `package.json`.
6. When nothing outside compositions lists it, the thin `directed-graph` package is retired (or
   kept as a composition for outside users; owner's call at that point).

Each batch must leave the acceptance check's count lower, never higher.

## 4. Amendments to VER31

### 4.1 §6.2: TypeScript stands on its own evidence

A TypeScript package MAY carry its own `assurance_report.json`, generated from its own `.warrant`
and its own runs, and is then judged as a primary package, not a lane. The lane mechanism stays for
packages that choose to mirror a Rust twin. Until TypeScript proof tooling lands (#22588) its claims
reach at most `tested`, `bounded(N)` or `exhaustive`, never `checked` or `proved`.

### 4.2 F2 and F5: the release bar

For a TypeScript package, F2 and F5 become:

| Id | Check |
|---|---|
| F2 | Every source file of the released package reaches **at least 95 % of lines and 95 % of branches**, enforced per file by the test program's coverage guard; a source file missing from the coverage report fails. |
| F5a | **Property tests** for every claim of the contract, with fixed seeds, run by F1. |
| F5b | **Fuzz tests** for every public operation that accepts data, with a fixed corpus and budget, run by F1. Nothing may crash, hang past its budget or leak input into an error message. |
| F5c | **Injected-fault tests** for every injected port: each failure the port can report is injected, and the package must refuse or recover as its contract says. A package with no ports states "none" and the gate checks that it declares no capabilities. |
| F5d | **Solver-backed checks** where a claim is a finite or bounded statement: the claim is encoded to CNF and checked with `test-bootstrap`'s solver, and the DIMACS file and the solver's answer are kept as evidence. Where no claim fits, the report says so per claim; that is not a failure. |
| F5e | **Generated conformance**: every implementation passes its contract's test-kit conformance suite, and every consumer's tests use doubles, not real implementations (VER37 R5). |

### 4.3 F8: first-party runtime dependencies

F8 forbids third-party runtime dependencies. VER37 R4 already keeps implementations off each
other's dependency lists; an implementation depends only on contracts. To meet the owner's rule
that compromising one package must not compromise its dependents, a published package MUST NOT
declare any runtime dependency, first-party included: the contracts code it uses (types, guards,
error codes) is **inlined** at pack time, and the artifact is checked to contain no import that
leaves it. The contracts packages are still published, so that consumers type against the same
interface (Q3). This is how REPO01 step 1d is met.

### 4.4 F13: capability qualification stays a hard floor

F13 stays required. The TypeScript runtime lane in §5 supplies one part of the
evidence. A trusted verifier must independently bind the source and exports,
declarations, shipped closure, generated interfaces, static and runtime
evidence, Warrant evidence, policy and checker identities, and exact artifact
under [VER35d §3](VER35d-required-capability-floor.md#3-qualified-follow-up)
and [#21161](https://github.com/adhithyan15/coding-adventures/issues/21161).
Until that handoff is implemented and passes on the actual candidate, the
release gate reports F13 `not-run` or refuses the candidate as applicable.

## 5. The runtime capability checker for TypeScript (VER08b, Node lane)

VER08b §12 left the Node lane as "may be impractical — then the lane stays static only". The owner
asks for it. The claim is VER08b's: *the package's full test program, run under an OS sandbox
derived from what the package declares and denying everything else, performs no operation outside
that set — and an independent observer agrees.*

### 5.1 Rings

| Ring | Mechanism | Role |
|---|---|---|
| 0, container | network none, read-only root, every Linux capability dropped, a generated seccomp profile | outer wall |
| 1, enforcement | a launcher built on `capability-os-sandbox` applies Landlock and a seccomp filter, then `exec`s `node`; the filter's allowlist is a versioned **Node baseline** (`rcg-baseline-node-1`) plus the declared capabilities | the kernel kills any other system call |
| 2, Node permissions | `node --permission`, with `--allow-fs-read` granting exactly the package's built files and its test fixtures | a second, independent refusal inside Node; never trusted alone |
| Observer | a trusted parent runs the child under `strace -f` and classifies attempted operations and their resources, starting before candidate or dependency initialization | must agree with the enforcement rings |

Feasibility observed on 2026-12-26 (Node v22.24.0, Linux): `node --permission` refuses an
undeclared file read with `ERR_ACCESS_DENIED` and allows it with `--allow-fs-read=<file>`, and
`strace -f` records Node's file opens.

### 5.2 Arming

Ring 1 covers the whole process and the run uses `--jitless` to keep the Node
baseline small. Only trusted runtime and harness setup may run before the
observer's trusted arming boundary. Arm before any candidate package or
shipped dependency is loaded or initialized, so a module's top-level code
is covered. The verifier checks that boundary and the continuous observation
of candidate execution. An unknown boundary or unobserved initialization
leaves qualification incomplete. Every Node baseline grant has a written
justification and a scope for the operations and resources it permits.

### 5.3 What counts as unexpected

The observer checks attempted operations and resource identities against the
declared capabilities and scoped Node baseline, starting at the trusted
boundary. Unresolved observations leave qualification incomplete. Record the
violation code and the minimum
operation details needed to check it. Environment reads from `process.env`
do not require a system call. Start Node with an explicitly scoped environment
and require separate, independently checked evidence for the environment
access rule. A syscall trace alone leaves that check unrun.

#### Node environment evidence

One candidate observer is Node's runtime trace of environment operations
(`--trace-env` and `--trace-env-js-stack`). A local Linux check on Node
v22.23.5 observed a top-level environment read with its module location.
It also observed queries, enumeration, writes and deletion. This is a
feasibility result. Qualification requires an independently verifiable
handoff.

An observer implementation using this trace must satisfy the following
requirements.

1. The trusted launcher starts the trace before loading the candidate, its
   closure or its test program. It pins the Node executable, trace profile
   and scoped initial environment. It checks the trace's continuity through
   initialization and test completion.
2. The verifier classifies each attempt by operation, key or enumeration,
   and origin. A Node baseline grant identifies an exact runtime origin and
   phase under the pinned executable. Reading the same key from candidate
   code requires a separate declaration. A record whose origin or scope
   cannot be resolved leaves the lane incomplete.
3. A trusted observer collects the records outside the candidate's write
   scope. The verifier accepts only records that it can attribute to the
   pinned tracer. Candidate output claiming success, an omitted or
   truncated trace, and an unverified trace channel cannot satisfy the
   check. Evidence records operation names, keys and origin where relevant,
   without environment values.
4. The VER35d handoff binds these records and the result of each control to
   the exact artifact, its capability declaration, the runtime and the
   observer policy. The environment trace supplies only the independently
   observed environment part of the full F13 decision.

### 5.4 Negative controls

Run a deliberate violation for each category covered by the policy. A file,
network, process or write violation must be refused by ring 1 and reported
by the observer. An environment access control must fail under the independent
check specified for that surface. Include a control at module initialization
and require the same recorded refusal. For an observer using Node's trace,
also exercise an undeclared read of a key used by the runtime baseline,
a presence query, enumeration, a write and deletion. Reusing a baseline
key must not inherit the runtime grant. Missing observations leave the
corresponding check unrun and block qualification.

### 5.5 Platforms

Linux is live. macOS and Windows report `not-live`, as VER08b §13 does; a release needs a live
Linux run.

## 6. Order of work

Each step is its own pull request, with tests and at least one negative control.

1. **This spec**, owner review.
2. **VER37 front slices on the pilot.** Use [VER04za](VER04za-warrant-generated-parsers.md)
   for the grammar-generated TypeScript front end and VER37 W1–W3, G0 and T1–T2
   for the contract syntax, emitter and drift check. Generate `directed-graph-contracts`.
3. **Test kit:** T3–T6 for `directed-graph`.
4. **`directed-graph-adjacency-implementation`:** the current code behind the factory; property,
   fuzz, injected-fault (none) and solver-backed tests (F5a–F5e); npm packaging (`dist/`, `files`,
   inlined contracts).
5. **Node runtime lane** (§5) with its negative controls, first on `directed-graph`.
6. **Gate changes.** Implement §4.1–§4.4 in `release_gate.py`, including the
   independent VER35d handoff. A dry run must demonstrate the complete floor
   on the actual `directed-graph` candidate and refuse each planted gap.
7. **Owner step.** After the publishing route in Q4 is adopted, the owner
   verifies the signed tag, publishable gate result and exact attested tarball
   before first publication under [VER31 §9.3](VER31-tiered-release-standard.md#93-trusted-publishing-and-the-first-version).
   The owner publishes the first version and sets up trusted publishing for later releases.
8. **Dependents move to contracts** (§3.1), batch by batch, with the fan-out acceptance check in
   place before the first batch.
9. Repeat 2–6 for `state-machine`, closing its open contract rows first; then `cli-builder`
   (closing D7, D11, D12, D15, D18, D19, #22691, #22976) with `cli-builder-composition`; then
   `test-bootstrap`.

## 7. What this does not claim

- No claim above `tested` / `bounded(N)` / `exhaustive` for TypeScript until #22588.
- The runtime lane shows what the test program did, not what other inputs could make the package do.
- A Node baseline that is too wide weakens ring 1; each entry is reviewed, and ring 2 and the
  observer are there because any single ring can be wrong.

## 8. Owner decisions (2026-12-26: "Approve as drafted")

Each question below was answered **yes**.

- **Q1.** Pilot `directed-graph` first instead of VER37's in-memory file system?
- **Q2.** Publish the generated test kits too, so outside consumers can test against the same
  doubles?
- **Q3.** Inline contracts into each published implementation (§4.3), while still publishing the
  contracts package for consumers to type against?
- **Q4.** Per-package release repositories in the `coding-adventures-dev` GitHub organization, each
  with its own approval: a separate spec before the first release?

## 9. Change record

- r1, 2026-12-26: first draft.
- r2, 2026-12-26: owner approved as drafted; Q1–Q4 answered yes.
- r3, 2026-12-26: §3.1, the owner's rule that dependents depend on contracts only, with the measured fan-out, an acceptance check and a migration plan; §6 step 8.
