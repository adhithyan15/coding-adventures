# KILN21 — Rebuild only what can see the change

| | |
|---|---|
| **Status** | r6. Revised after adversarial review rounds 1 to 5 and the owner's decisions 1 to 11 of 2026-12-22. This is a specification only; nothing in it is implemented except where a rule is marked **today**. Earlier revisions: r1 `f1c2c53d253`, r2 `c71afe327e5`, r3 `123d8c052b2`, r4 `f100ed4f70f`, r5 `655a199dbf9`. |
| **Owner** | The build-tool / Kiln lane. |
| **Applies to** | The Go build tool's change detection (`code/programs/go/build-tool`), the CI workflows that read its plan, and later a successor to KILN08 (§9). |
| **Companion** | [VER36](VER36-warrant-interfaces-and-contract-packages.md) r5 says what a contract *is*: Warrant source, generated interfaces, views, doubles, bridges, the test armory and the CWE suite. This spec owns what the *build* does with contracts. |
| **Related** | [KILN00](KILN00-kiln-build-system.md) §10 (the ledger this spec reuses), [VOS01](VOS01-component-contract-model.md), [VOS02](VOS02-interface-contracts-and-profile-linking.md), [VER29](VER29-layer-contract-linking.md) §5.3.1 and §11.2, [KILN18](KILN18-hermetic-verified-roadmap.md) §3.4, [KILN19](KILN19-source-control-port.md), [KILN04](KILN04-traced-read-sets.md), KILN08, KILN10, `build-plan-sharding.md`, `ci-gate-registry.md`, CLAUDE.md rules 16 to 19; pull requests #22499 and #22507; issues #22497 and #22504. |

Every rule is marked **today** (it exists, and the citation says where), **proposed** (in an open
pull request) or **planned**. A planned check is never reported as a pass. Counts are from
`origin/main` at `c6ac4484d17` (2026-12-22) unless a section says otherwise; "review round N" marks
a reviewer's count I did not repeat.

## 0. Decisions

### 0.1 The owner's words, 2026-12-22, verbatim

> **O1.** "very strong interface guarantees in such a way that Hyrum's Law is impossible in this repo
> and as long as the interface remains correct we shouldn't be rebuilding the world."
>
> **O2.** "When the lexer changes public API, the only thing that should be rebuilt are the people
> updating or consuming the new API. And each of those packages should have their own public API if
> they choose to expose one as long as that public API hasn't changed, the callers of the package
> that consumes the lexer do not have to be rebuild"
>
> **O3.** "is there a way we can adopt something like our own version of Apache Thrift or something
> like that where interfaces are defined maybe in one unified language as we are trying to often
> replicate this across languages and then we use that to generate the Rust code and other language
> code and we can only have callers have access to that interface file. The other option is to
> split up the interfaces into their own packages and then only interfaces are allowed as
> dependencies. The actual implementation is not allowed to be accessed."
>
> **O4.** "We also played around with making Warrant an algorithm definition language and as part of
> that it defines interfaces as well. We can eventually retire required_capabilities.json. It mixes
> several responsibilities at the moment."
>
> **O5.** "And tests cannot depend on the real one. Only the actual application or something that is
> composing all of this can depend on the actual implementation. Everyone else gets mocks, spies,
> stubs and hostile inputs and others."
>
> **O6.** "And can we make Hyrum's law impossible here by using the spies, mocks, stubs or others
> return stuff in totally unpredictable order that anything that dependns on ordering guarantees
> might start to break?"
>
> **O7.** "I want the interface package and implementation package everywhere."
>
> **O8.** "the real lexer is not used in a lot of places is true for now. But that will not be the
> case long term."
>
> **O9.** "The idea is for me to swap out the implementation of a lexer or have a JS package talk to
> a Rust lexer without having to do a lot of manual or agentic work"
>
> **O10.** "The package count in my head is an irrelevant metric. What is more important is how
> loosely or tightly coupled things are. Can I update things inside a package fearlessly without
> having to worry whether I broke something several layers up for example"
>
> **O11.** "More importantly please make sure that Warrant generator provides you with tests for
> common CWE classes and make sure that they also pass"
>
> **O12.** "We can restore the main build. But the main build cannot be a full build that rebuilds
> the world. This is because the main builds were consuming all the runners and were starving CI"

**The owner's answers.**

| When | Decision |
|---|---|
| After round 2 | Per-caller views: **adopt**. Generated code: **commit it, with a regeneration check**. Safety net: **rely on the daily full build** (superseded by O12). Pilots: SourceControl and directed-graph (the latter since replaced). |
| After round 3 (decision 8) | **Make `main` green first** (#22497). The promise is "**cannot break any test above it**". The catch-up base is the last successful `main` run (amended by decisions 9 and 11). |
| After round 4 (decision 9) | **Choose the pilot by measured criteria**: at least 3 real API callers, at least 5 changes in 5 weeks, a small closure; the pick returns to the owner **before any work starts**. **Q7 approved** (#22504): what was planned but did not pass carries forward until it passes, in durable state with a single writer. |
| After round 5 (decision 11) | **Carry-forward is a per-package last-pass watermark** with no run-level base chain (§8.3). **Pass records reuse KILN00 §10's ledger**; the merge is a job in the same run, never `workflow_run`; KILN00's rollback high-water mark is kept (§8.4). **The pilot is re-measured** across Rust, Go, Python and TypeScript, counting only cut-eligible changes and weighing each lane's use checker; the top three return to the owner (§12.1, Q10). This supersedes decision 10 (`nib-iir-compiler`). |
| After r6 (decision 12) | **The cutoff pilot is `typescript/logic-gates`** (§12.1, Q10): 10 callers, 5 of 5 changes cut-eligible, closure 26, no foreign types. I16 (the TypeScript emitter and use check over the tsc API) moves ahead of the Rust I13 work. |

The coordinator's technical calls, which the owner may revise: "green" is per package and per OS;
bridges get an artefact edge; test infrastructure is a role; Mosaic smoke crates are test assemblies
(§2.1).

### 0.2 The promise and its scope

> **An edit to a package that keeps its contract green cannot break any test above it.**

**Scope** (round 4, M-9). It holds for an implementation-only edit to a package `P` that meets the
eligibility predicate (§4.5): in particular no forbidden incoming edge, no build-time or tool edge,
and no untraced reader.

For every other package the promise weakens to this: every test that can see the edit runs in the
same pull request, to the extent that the reverse closure is complete. Today's counterexamples: the
Mosaic smoke crates that link the lexer (§2.1); the 5 `grammar-tools` build-dependents; VOS tool
runs over `lexer`, `parser` and `sha256` (`repository_inputs.go`, `vosToolPaths`); `sha256`'s dual
role; runtime readers (§2.2 rule 4); every ratchet site. **Why it holds in scope:** callers' tests
never link the real implementation (D2); they see only their view and the doubles behind it.

**What it does not cover.** Roots' and test assemblies' own tests are above `P`, do run, and may
fail. With the contract suite (VER36 §5.7), output-space coverage (VER36 §4.5) and production, they
check **shipped behaviour**; §8.6 counts each kind of failure. Success is coupling (§1.3).


### 0.3 Decisions

| # | Decision | Section |
|---|---|---|
| D1 | Every reusable package is a contract plus one or more implementations, with no size threshold (O3, O7). Per lane, a contract is up to **three packages**: `-contract`, `-contract-doubles`, `-contract-armory`. | 2.1 |
| D2 | **The dependency rule.** Only composition roots depend on implementations. Nothing depends on a root except through an **artefact edge**. Cross-package reads are forbidden, except declared published data. | 2.2 |
| D3 | Callers' tests get generated doubles that vary every open dimension (O5, O6). This makes reliance visible, not impossible. | 5 |
| D4 | **Per-caller views.** `V(C, K)` digests a behaviour descriptor of what `C` can observe. Views are enforced by a type-obligation analysis; whole-value operations view every field, transitively. A check that did not run makes `V` unknown. | 3.1, 3.4 |
| D5 | The digests `I`, `D`, `S` and `V` map onto the three packages and the caller's view. | 3.1 |
| D6 | Generated code is committed. The regeneration check is **required**: cut build jobs wait for it. | 3.2 |
| D7 | Swapping is one line at a root. A cross-language implementation is a generated bridge that passes the vectors and the CWE suite (O9). | 2.6 |
| D8 | `main` runs an **incremental catch-up build** on Linux (O12). **Proposed** (#22499): its base is the last successful run. **Planned** (decision 11, #22504): a per-package **last-pass watermark** replaces any run-level base; nothing past the cap is dropped silently. | 8.2, 8.3 |
| D9 | Base-revision tools compute the cutoff decision from committed bytes. Roles and views are read from base. Cutoff decisions are recorded in the plan but **never relied on after the run**: classification recomputes them. | 7.1, 8.6 |
| D10 | **Pass records** live in KILN00 §10's ledger, merged by a job in the same run. They defend against accidents, not malice. | 8.4, 8.5 |
| D11 | Escapes split into **digest escapes** (cutoff's error) and **semantic escapes** (the contract's weakness). | 1.3, 8.6 |
| D12 | **Pilots.** SourceControl for the language, in three steps. The cutoff pilot is chosen by §12.1's procedure; the owner chose **`typescript/logic-gates`** (decision 12, Q10). Both S-green and a green pilot closure are entry criteria. | 12 |
| D13 | r1's extracted-surface fallback is not planned. | 10 |
| D14 | **One eligibility predicate** decides whether a caller may be skipped; every other section refers to it. | 4.5 |

## 1. Why

### 1.1 The case that prompted this

Pull request #21934 touched `rust/lexer`, `rust/parser`, `rust/grammar-tools` and the program
`grammar-tools`: a rewrite inside `grammar_lexer.rs` (+1,210, −373); **new public items** in all
three crates (`next_token_in_mode`, `ResumableLexer`, `relex` and others); and a changed operation
(`parse_parser_grammar` now refuses a relex section). Detect computed "4 packages changed, 985
affected"; one unsharded Windows row built 879 packages and twice hit the 6-hour limit.

### 1.2 Coupling today

| Package | Direct dependents, build graph (round 2) | Transitive closure (round 2) | Build tool's selection (round 2) | Direct Cargo dependents |
|---|---:|---:|---:|---:|
| `rust/lexer` | 344 | 827 | 569 | 179 (175 normal, 4 dev) |
| `rust/parser` | 309 | 771 | 513 | 146 (143, 3) |
| `rust/grammar-tools` | 311 | 829 | 607 | 123 (121, 2), plus 5 build |
| `rust/sha256` | — | — | — | 182 (74 normal, 108 dev) |

Cargo edges are not the whole coupling (round 4, H-5): `vos-manifest` reads `vos-sched-contract`'s
files through `include_bytes!`, its BUILD runs `vos-link` and `vos-model-sat`, and
`repository_inputs.go` re-selects it on any `vosToolPaths` change. §12.1 finds the same in most Rust
pilot candidates.

### 1.3 How coupling is measured (planned)

The build tool records these per merge, and a ratchet (KILN18 §3.4) keeps each from rising.

| Metric | Definition | Target |
|---|---|---|
| **Blast radius** of an internal change to `P` | the size of `verify_set` when only `P`'s implementation changes | `P`, its suites, and the roots that wire `P` |
| **Verification depth** | the longest path from a changed package to a member of `verify_set` | 1 for an implementation change; 1 per changed view for a contract change |
| **Edges onto implementations** | edges (test, build and tool edges included) from a non-root onto an implementation or an unclassified package with dependents, plus untraced cross-package reads | 0 |
| **Digest escapes** | a package that a cutoff decision skipped and that later fails, confirmed, in an uncut run (§8.6) | 0; any one revokes cutoff |
| **Semantic escapes** | a root or test-assembly failure, or a production report, after a change whose contract and callers' tests passed | measured, not gated; each adds a vector |

**Digest escapes** measure whether cutoff is sound: for an in-scope package an implementation-only
change cannot produce one, so they come from a hole in a digest or in view enforcement, or from an
incomplete reverse closure. **Semantic escapes** measure the contract's strength (O5).

### 1.4 Why the rebuild is a symptom

Rebuilding every dependent is the only safe policy while a dependent may rely on anything a package
does (Hyrum's law). Cutoff is sound only with a second half: callers reach only the contract, and
what it leaves open reaches them varied.

## 2. Packages and edges

### 2.1 Roles (planned)

Roles are recorded with VOS02's `vos.toml` schema (`kind`, `contract`), widened to the whole
repository (VER36 §9.2).

| Role | What it is | May depend on (every target, test, build and tool edge included) | Depended on by |
|---|---|---|---|
| **Contract** (`<name>-contract`) | The generated interface, digest `I`. | Contracts | anyone |
| **Contract doubles** (`<name>-contract-doubles`) | Generated doubles, the behaviour descriptors and the conformance shim, digest `D` (VER36 §4). | Its contract; test infrastructure | test targets only, including roots' and test assemblies' test targets; **never a shipped target** |
| **Contract armory** (`<name>-contract-armory`) | The generated suite, vectors (copied from the contract source and from registered consumers), the CWE suite and its fixtures, digest `S` (VER36 §5). | Its contract and doubles; test infrastructure | test targets of implementations and bridges only |
| **Implementation** | Realises a contract: VOS02 `production`, `reference` or `any`. | Contracts; in test targets, test infrastructure and its contract's armory | roots; its own test target |
| **Bridge** | A generated implementation in lane A backed by lane B (§2.6). | Contracts; an artefact edge, supplied as a capability | roots |
| **Application** | `code/programs/**`; it ships. | Anything except another root, other than through an artefact edge | nothing, other than through an artefact edge |
| **Assembly** | Wires implementations for shipping: a VOS02 profile, or a wasm or native module. | Anything except another root | artefact edges only |
| **Test assembly** | A root whose only purpose is tests with real implementations. | Anything except another root | nothing |
| **Test infrastructure** | `test-bootstrap` (121 dependents: 117 dev, 4 normal), the doubles runtime, simulated hosts and CWE observers (VER36 §5.7). | Contracts, test infrastructure | test targets and contract doubles or armory packages only |
| **Negative-control fixture** | A known-vulnerable subject that a generated test must fail, generated inside `-contract-armory` (VER36 §5.7.3). | Its contract | armory test targets only; **never a root** |

**Mosaic** (round 4, M-6). The 24 `code/packages/mosaic/*` smoke crates have Cargo dev dependencies
on the `mosmodel`, `moslayout` and `mosstyle` compilers, so their test binaries link the real lexer
and parser. They become **test assemblies**: nothing depends on them (Q8). **`sha256`'s dual role**
(Q1): 182 direct dependents (108 dev, 74 normal); as test infrastructure for generated harnesses
(VOS01 SH12) it is keyed on its full source digest and is outside the promise's scope.

### 2.2 The dependency rule (planned)

1. **Only roots depend on implementations.** An application, assembly or test assembly may depend
   on an implementation or a bridge. An implementation's own test target may depend on it.
2. **Nothing depends on a root**, except through an **artefact edge**: a root may consume an
   assembly's *built output*, keyed on that output's digest. A **tool edge** is the build-time
   counterpart, a BUILD that runs a program; any package may have one, listed in metadata and keyed
   on the **built program's digest**, which covers every implementation it links (§4.3; round 5,
   M-9). Today `vos-model-sat` depends on the program `vos-link` as a library: a ratchet site.
3. **A `reference` implementation is an implementation.** VOS02 §3.1 calls it "an executable
   oracle"; that use is confined to roots.
4. **No cross-package reads.** No package reads a file in another package's directory by any route
   (`include*!`, `#[path]`, `build.rs`, runtime I/O, `importlib`, deep imports). The exception is a
   contract's **declared published data**. For example, `vos-sched-contract`'s `contract.vos` and
   `warrant/*.part` are published data: an edit to them re-verifies every declared reader.
   **Census:** 179 `include*!` sites in 76 Rust files reach another package (round 3); 329
   string-literal paths name another package, in 55 files across 12 crates (round 4), a crude upper
   bound until S-trace (§3.5). Non-package directories (`code/specs`, `code/grammars`,
   `code/fixtures`) are repository inputs with declared consumers.
5. **Restricted packages.** Only test targets may depend on `-contract-doubles`; only
   implementations' and bridges' test targets on `-contract-armory`; no root on a negative-control
   fixture (a lint in VOS01 SH16's style).
6. **Role changes.** They need code-owner review (Q3), are counted by the ratchet, and are read from
   base (§3.6).

### 2.3 The ratchet (planned)

A committed baseline of **sites**, in KILN18 §3.4's shape, holds every edge that rules 1, 2, 4 or 5
forbid, and may only fall. It starts with `lexer`'s 179 Cargo edges; rule 4's cross-package reads
(including §12.1's `include_str!` proof tests); `test-bootstrap`'s 4 normal edges; the Mosaic dev
edges; `vos-model-sat → vos-link`; and the VOS edges outside Cargo (round 4, H-5), including
`vos-link`'s test reading `vos-sched-rr`, which no input row selects today. `rust/lexer`'s unused
`directed-graph` dependency is removed in S1.

### 2.4 What callers' tests get

Callers' tests get generated doubles (VER36 §4): a scriptable stub (`assume`, `expect_real`), a spy,
a mock and a hostile double. Real implementations are exercised by their armory, and by roots' and
test assemblies' test targets through the conformance shim, which never ships.

### 2.5 Rust: generic view bounds

A Rust caller is **generic**, bounded by its view traits (`<L: LexView + ParseView>`); one profile
trait with associated types keeps parameter lists short (VOS02 §5.1). `&dyn` is used **only at a
root, over the full trait**: a `&dyn ViewB` cannot be passed on as a `&dyn ViewC`, but
`<H: ViewB + ViewC>` composes. VOS class K contracts use a `no_std`, no-alloc, no-`dyn` profile
(VER36 §3.5). Costs: monomorphisation moves to roots; type parameters grow with stack depth.

### 2.6 Swapping, and cross-language bridges (planned)

Swapping is one line at a root. A **bridge** is generated from the contract (VER36 §3.6); its foreign
artefact is built by a lane-B **assembly**, consumed by the lane-A root through an artefact edge, and
handed to the bridge as an **injected capability handle** (CLAUDE.md rule 17). It passes lane A's
vectors and the CWE suite against the rebuilt artefact. The 45 wasm wrappers are bridge candidates.

## 3. Digests

### 3.1 The digests (planned)

Each digest is SHA-256 over a tag and the listed bytes. Base tools compute it (§7) from
**committed** files.

| Digest | Package | Covers | A change re-verifies |
|---|---|---|---|
| `I(K)` | `-contract` | canonical Warrant source; generated interfaces; digests of foreign items reachable from the surface (§4.4) | every implementation and bridge of `K`; every root and test assembly whose closure contains `K` |
| `D(K)` | `-contract-doubles` | the whole doubles package | its own checks (vectors against every double, sabotage controls); implementations and bridges of `K`, whose armory tests use doubles (round 4, L-3); roots' and test assemblies' test targets using the shim. **Not callers**: they see doubles only through `V`. |
| `S(K)` | `-contract-armory` | vectors, armory, CWE suite, copied consumer vectors, traced reads (§3.5) | every implementation and bridge of `K`, and the roots that wire them |
| `V(C, K)` | the caller's view | (a) the generated view code that `C` compiles against; (b) a canonical **behaviour descriptor** of the doubles projected onto `C`'s viewed paths: each viewed operation's signature, codes, open dimensions and schedules, and per viewed field path a **generator id**, but not the doubles' code bytes; (c) the promises, codes and claims that constrain viewed items, projected onto them, but not vectors (INFO-4); (d) the full trait header; (e) for every record `T` that `C` uses whole (§3.4), `T`'s full field list and declared derives, **closed transitively** over the field types of whole-used records | `C`, compile and tests. Propagation continues only if `C`'s own `I` changed. |

**The generator id** (round 5, M-5) is SHA-256 of the canonical description that determines the
generator's output: the field's type, closed transitively over named types (fields, variant cases,
enum cases); its constraints; its open dimensions; and the doubles-runtime version. A type gaining a
case, a constraint or a nested field therefore changes the id of every field path that reaches it.
**The type of a viewed field is viewed** as a signature type is (VER36 §3.3): its name, and its cases
if it is a variant or enum, because doubles may return any of them.

**What makes `V` work.** Doubles are assembled by the shared runtime (a global input, §7.2) from
per-(type, field) generators, so adding a field changes no viewed descriptor; the hostile double
draws per **field path**; view bytes are a **pure function** of `V`'s inputs. Hence **"additions
verify nobody"**: an added operation or type changes no `V`; an added field changes `V` only for
callers that use that record, or one containing it, whole; an added case of a viewed variant or enum
changes `V` for every caller viewing it. Warrant source is hashed byte-exact after removing comments
and layout.

### 3.2 Committed generated code, and the required regeneration check (planned)

Interfaces, views, doubles, armory and bridges are committed (the owner's answer). Base tools select
the regeneration check through a gate over every contract and view source, the generator and every
generated path; when selected, every **cut** build job `needs` it and its failure blocks the merge.
This stops source edits with stale generated code from keeping `V` unchanged. The precedent is thin:
two grammar regeneration checks cover **10 of 102** committed `_grammar.rs` files (round 4).

### 3.3 One digest per package, unknown otherwise

None of the three contract packages has `cfg` or Cargo features; the split keeps test code out of
production builds. A digest is **unknown** when an input cannot be computed, a lane has no generated
interface, a base digest is missing, the contract or view is new at head, or the view check did not
run. Unknown is never "unchanged": it verifies the uncut closure (§4.5, E1).

### 3.4 Views are enforced, whole values included (planned)

VER36 §3.3 enforces views per lane by a **type-obligation analysis**, not a list of idioms (round 5,
M-6), read from the type checker's own records. **Rust** (rustc driver): every trait obligation
`T: Tr` selected for a contract record `T`, including those inside standard-library and other
generics (`assert_eq!` on `Vec<T>`, `HashSet<T>`, `.sort()`, `Result::unwrap` needing `E: Debug`),
where `Tr` observes fields, views `T.*`. **Go** (`go/types`): converting a value whose type contains
a contract record to `any` or to a non-view interface views `T.*`, which covers `assert.Equal`,
`cmp.Equal`, `fmt` and `encoding/json` without naming them. **TypeScript and Python**: projections
show only viewed keys, so `T.*` applies only to values that are not projections (round 5, L-11).
**Fallback:** what the analysis cannot resolve views `T.*`; an analysis that failed or did not run
makes `V` unknown. Negative controls: an undeclared accessor; `assert_eq!(vec, …)` and
`assert.Equal(t, rec, …)` followed by a field addition; a nested record gaining a field under a
whole-value user of the outer record.

### 3.5 Traced reads (planned; round 5, M-10)

Cutoff needs every reader known (§4.5, E3). The complete answer is **repository-wide tracing**
(KILN04; KILN18 §4.1 H1), slice **S-trace**: one traced Linux full build a week, sharded like
KILN04's census workflow (`home: runner`, traced shards of at most 180 minutes). It costs a Linux full
build's runner time times `strace -f`'s overhead, unmeasured until its first run. Until then the
**pilot proxy** applies: §2.2 rule 4's census, every `repository_inputs.go` row naming the package,
and one traced run of the pilot's reverse neighbourhood. The residual risk is a reader outside it that
builds a path at run time. S-trace is an entry criterion for S5, not S3 or S4.

### 3.6 Roles and views are read from base (planned)

Roles, views and `vos.toml` are read at the base revision. Any role change in a pull request gives
that package's closure **no cutoff** in that run.

## 4. What a change verifies

### 4.1 The table (planned)

| What changed | `verify_set` |
|---|---|
| An implementation `P`, only | `P`; its armory, consumer vectors and CWE suite; every root and test assembly that wires `P`, **if** §4.5 holds for `P`; otherwise `P`'s full reverse closure |
| A lane-B implementation backing a bridge | the rebuilt artefact; every bridge backed by it, running lane A's vectors and CWE suite; roots consuming that artefact digest |
| `I(K)`, `D(K)`, `S(K)`, `V(C, K)` | §3.1 |
| A consumer vector of `C` targeting `K` | `K`'s armory, which receives the copy, and the implementations of `K` |
| Test infrastructure, or `sha256` in that role | its full reverse closure through test edges; no cutoff |
| A negative-control fixture | the armory test targets that use it |
| A build-time or tool edge | keyed on the built program's digest (§4.3); no cutoff through it |
| Declared published data | every declared reader |
| A global input (§7.2) | cutoff disabled for the run |
| Anything for which §4.5 fails | the uncut closure |
| Files the pull request edits | always in the set |

### 4.2 #21934, stated honestly

None of this applies until the lexer is behind a contract (S5). Once it is: **the new items** are in
no existing view, so no existing caller's `V` changes; `parser` and the `grammar-tools` program
consume them in the same pull request and are verified because it edits them (O2). **The rewrite**
verifies the implementation, its suites, and its roots and test assemblies.
**`parse_parser_grammar`'s new refusal** changes `V` for callers whose view names that operation,
**if** the contract records it as a `rejects` clause or a code; otherwise only the suites and the
roots see it, which is a semantic escape. **The 24 Mosaic test assemblies** run for every lexer or
parser change.

### 4.3 Build-time and tool execution (round 5, M-9)

When `P` runs while `C` is built or checked, the edge is keyed on **the built program's digest**,
which covers every implementation it links. Detect computes it from what determines the binary: the
source digest of the program's whole build closure plus toolchain pins (later, its KILN02 action
key). Artefact edges are keyed the same way. So a change to `parser`'s implementation, which
`vos-link` links, re-verifies `vos-sched-contract`, whose BUILD runs `vos-link`. Generator output
cutoff is deleted.

### 4.4 Re-exports and foreign items

A contract refers to another contract's type and never re-publishes it (VER04n OF2). `I` and `V`
include the digests of the foreign items they reach. A foreign item from a package without a
contract is digested as that package's full source, so its every change re-verifies.

### 4.5 The eligibility predicate (planned; round 5, M-12)

This is the **only** definition of cutoff eligibility; "nothing else can depend on `P`" is computed
by its rows E3 and E4, never assumed. Caller `C` may be skipped for contract `K` only if every row
holds. The build tool records each row's result per package in the plan.

| # | Condition | Source | Until built |
|---|---|---|---|
| E1 | `K` has a generated contract in `C`'s lane; `I`, `D`, `S` and `V(C, K)` are all known at base and head | §3.1, §3.3, §7.3 | false |
| E2 | The view check ran for `C` in this run, including the type-obligation analysis | §3.4; VER36 §3.3 | false |
| E3 | Every reader of `K`'s packages is traced (S-trace), or, for the pilot, the proxy of §3.5 holds | §3.5 | false |
| E4 | The ratchet holds no forbidden, build-time or tool edge onto `K`'s packages, and no repository-input row names them | §2.3 | per package |
| E5 | Every implementation of `K` passes the mutation gate: 95% overall, 80% per operation, 100% of CWE-tagged mutants | VER36 §7 (I15) | false |
| E6 | Output-space coverage: the hostile double can produce every recorded output class | VER36 §4.5 (I7) | false |
| E7 | Every implementation and bridge of `K` is conforming on that OS: armory and CWE suite green, nothing unproven without a non-claim | VER36 §5.7.3 | false |
| E8 | If the regeneration check is selected, every cut job `needs` it | §3.2 | false |
| E9 | No global input changed; no role changed; roles and views were read from base | §7.2, §3.6 | per run |
| E10 | `K` is not revoked, and the revocation list is readable | §7.3, §8.8 | per run |
| E11 | The run is a pull-request run, without `-force`, `ci-full-build` or `ci-no-cutoff` | §6 | per run |
| E12 | `K`'s closure is green on every OS (§8.6), and S-green holds | §12.2 (S3 entry) | false |

## 5. What cutoff claims

### 5.1 Soundness

> Skipping a caller is sound **to the extent that `V` covers what the caller's tests observe** and
> the reverse closure is complete.

For an in-scope `P` (§0.2), an implementation-only change loses no test signal. For a contract
change, soundness rests on `V` (§3.1) and enforcement (§3.4). Whether the real implementation matches
the doubles is the contract's strength, which VER36 checks (vectors, replay, output-space coverage,
the mutation gate, and the CWE suite with external observers and per-site witnesses).

### 5.2 Open behaviour is varied, which makes reliance visible, not impossible

The contract decides every observable dimension; doubles vary each open one from an injected seed,
and shims in roots' **test** targets re-scramble the real implementation's. **Reliance on a
declared-open dimension fails in the caller's own pull request**; VER36 §4.6 maps the routes left
open.

## 6. `verify_set` and the uncut sets

The plan gains `verify_set` **per OS**, beside `affected_packages` (as `platform_overrides` sits
**today**), which keeps the uncut closure. Only pull-request build jobs read `verify_set`. `cigates`
decisions, repository-input consumers, fixture seeds, prerequisite expansion, `main` pushes,
schedules and `workflow_dispatch` keep the uncut closure. Cutoff is turned off by `-force` and the
`ci-full-build` label (**today**, `build-plan-sharding.md`) and a `ci-no-cutoff` label (**planned**).
The plan records, per skipped package, the reason, the digests compared and §4.5's result.

## 7. The trust root

### 7.1 Base tools decide only the cutoff (round 5, M-4)

**Today** detect builds the build tool from the pull request's own checkout and diffs
`origin/main...HEAD`. **Planned:** a pull-request run's **base** is `merge-base(origin/main, head)`,
the newest `main` commit in the head's ancestry, so it does not depend on when the run happened. The
head build tool computes the **uncut plan**; a build tool built from that base computes **only the
cutoff decision**, over committed bytes, and the plan records the base SHA. The decision is a pure
function of (base tools, base bytes, head bytes), so classification recomputes it **exactly** (§8.6).

### 7.2 Global inputs disable cutoff

**The list** is what CI's build path executes: `.github/workflows/ci.yml` and the actions it uses;
the scripts it invokes, named explicitly; `mise.toml` and `toolchain-pins.json`; `ci-gates.json` and
the **non-package** paths its gates list (round 4, L-11); `.cargo/`, `code/.cargo/`,
`code/packages/rust/.cargo/`; the workspace `Cargo.toml`; the build tool **and its build closure**,
the canonicaliser, the Warrant generator, the doubles runtime and the bridge generator; the
revocation list. The 105 package and program globs gates list (round 4) are **not** global; they
select gates as package changes. A package's own `BUILD` or `BUILD_<os>` disables cutoff for its
closure.

**How often.** 34% of first-parent commits touching Rust packages touched `Cargo.lock` (round 5); the
share under this list is measured in S1, per-package `Cargo.lock` treatment is part of S3, and §12.1
counts it per pilot candidate.

### 7.3 Missing evidence

A missing base digest, or a contract or view that is new at head, is unknown. An unreadable
revocation list means **every contract revoked**. An unreadable pass ledger changes only the `main`
catch-up plan (§8.5), never a cutoff decision.

### 7.4 What this does not defend against

`pull_request` runs use the pull request's own `ci.yml`, which is not in `.github/CODEOWNERS`. Base
tools defend against accidents, **not** against a malicious pull request. The real control is
code-owner review (Q3).

## 8. The main catch-up build, pass records and escapes

### 8.1 What exists today

**Pushes to `main`** run incremental detection on **Linux only**, unsharded, with a 300-minute step
timeout, diffing `github.event.before..HEAD`. The concurrency groups `head`, `schedule` and
`dispatch` (`ci.yml` line 79) never cancel a running `main` run (line 83), but GitHub keeps only the
newest **pending** run per group, as `vos-capacity-full.yml` (line 77) and VOS30 §9.12.2 already
record (round 5, INFO-4). Read on 2026-12-22, the last 100 `push` runs were 85 cancelled, 12
successful, 1 failed and 2 waiting. **Full builds** run on Linux every 6 hours and on macOS and
Windows daily, in one `schedule` group, so a long run makes the others pend and drop; one started
2026-12-21 03:46 was still running a day later. The last successful scheduled run is from
**2026-11-28** (`2e447a8ef95`, 1,149 first-parent commits ago); #22497 tracks it, and the owner made
it top priority. `build-plan` is kept 1 day (line 912). `main` receives about 50 commits a day.

**Proposed in #22507** (open; round 5, L-2): `schedule` splits into `schedule-cross-os` and
`schedule-linux`, giving **four groups**, so the Linux full build no longer drops behind the
cross-OS one. §8.3 relies on that build, so #22507 is an entry criterion of S-main-2.

### 8.2 The catch-up base proposed in #22499 (round 5, L-1)

**Proposed in #22499** (open at `c6ac4484d17`): the base is the head of the newest **successful**
`main` push run, read through the Actions API (`detect` gains `actions: read`). It must be 40
lowercase hex characters, present after a bounded fetch, an ancestor of `HEAD` and of
`event.before`, 1 to 50 first-parent commits behind `HEAD`, and diffable with
`GIT_NO_LAZY_FETCH=1`; otherwise the step warns and falls back to `event.before`, then `HEAD~1`, and
never forces a full build. It does not shard. **The hazard** (round 4, H-1; #22504): past 50 commits
a red streak falls back to `event.before`, whose narrow closure passes and becomes the next base, so
the merges in between are **silently dropped**. **Under decision 11** the watermark (§8.3) supersedes
this base; #22499's guards are applied to every pass record's revision (§8.4), and its range rule is
the fallback when the ledger cannot be read (§8.5).

### 8.3 The last-pass watermark (planned; #22504; decisions 9 and 11)

`idx(r)` is the first-parent index of `r` on `HEAD`'s first-parent chain, defined only when `r` is on
it. Only **uncut** trusted runs write pass records (§8.4): catch-up runs and scheduled or dispatched
full builds. `lastpass(X, os)` is the greatest `idx(r)` over `X`'s records on `os` whose revision
passes #22499's guards and is on the chain. **Floor:** if `X` existed at the genesis revision `G`
(§8.5), `lastpass(X, os) ≥ idx(G)`. If `X` is newer than `G` and has no record, `lastpass` is
undefined. A catch-up run at `HEAD` plans, on Linux:

```text
selected = { X in graph(HEAD) : X in rclosure_HEAD(packages(diff(lastpass(X), HEAD))) }
         ∪ { X in graph(HEAD) : lastpass(X) undefined }
gates    = { g in ci-gates.json@HEAD : g is selected by diff(lastpass(g), HEAD) }
```

- **Grouping.** Packages are grouped by `lastpass` value `L`; each group costs one `git diff` and
  one reverse closure, and selection is **membership** in it, never a reverse closure of `X` (round
  5, L-6).
- **The cap** (decision 7, Q5). A group with `idx(HEAD) − L > 50` is not built: its selected members
  are **awaiting the full build**, named in a `::warning::` and the step summary, and the next Linux
  full build's passes raise their watermark. Undefined `lastpass` is never deferred: **a new package
  builds until it passes**. A run's work is bounded by windows of at most 50 commits (round 5, M-3).
  Each Linux full build refreshes every passing package's record about 12 merges apart, so normally
  only packages red for a day pass the cap; if no Linux full build completes for 24 hours, the run
  raises an alert, because most groups then pass it.

- **A persistently red `P`** costs `P`: its dependents, skipped behind it, stay selected. **Lag
  only adds work**: a late or lost record leaves `lastpass` too low; only a false pass record can
  raise it (§8.4, trust).
- **The invariant.** For every merge `m` after `G` and every `X` whose uncut closure `m` touches,
  either an uncut run passed `X` at or after `m`, or `X` is in the current plan, or `X` is named as
  awaiting the full build. Nothing is dropped silently.

There is no run-level base, chain or hole (round 5, H-1, H-2). Catch-up runs use `K = 3` and the
epoch of `HEAD`'s committer date, `HEAD` being VER36 §4.3's base for a `main` run (round 5, L-4); an
epoch-only failure is a `reliance-bug` and stays selected until it passes or is quarantined.

### 8.4 Pass records in KILN00's ledger (planned; decision 11; round 5, H-3, H-4)

**The store** is a `lastpass/` directory of KILN00 §10's ledger, beside its action-key passes and
`manifests/`: the same record format, strict canonical decoding and caps (§10.1), trust rule
(§10.2), `ledger.Merge` with `MergeOptions.HighWater` (§10.5), and storage in the Actions cache with
snapshots named by sequence. There is no ledger branch and no `contents: write`. **A record** is a
KILN00 `pass` record whose `key` is SHA-256 of `kiln21-lastpass/1`, target and OS (one key per
target and OS, so compaction keeps one record each); `target` is a package (`rust/parser`), a gate
(`gate:<id>`), `genesis`, or a merge marker (`run:<id>/<attempt>`); `revision` is the run's head;
`run` is `<run id>/<run attempt>`; `at` is the revision's committer date, so the newest record is
normally the greatest index, and when it is not (skew, or a later run at an older head) the
watermark drops, which costs a rebuild. No tombstones are written: a pass at `r` stays true of `r`.

**Writing.** Each build shard of a trusted run uploads `lastpass-delta-<os>-<shard>-<attempt>`: the
targets that **passed** in that attempt (never skipped, failed, SKIPPED-optional or cancelled ones).
A `lastpass-merge` job in the **same run** `needs` every shard, runs `if: always()` on trusted runs
only (default ref; `push`, `schedule` or `workflow_dispatch`), with `contents: read` and
`actions: read`. It:

1. reads the **high-water mark**, the largest `lastpass-mark-<os>-<attempt>` artefact of completed
   trusted runs in retention, through the Actions API, so the mark is outside the snapshot;
2. restores the newest `kiln-lastpass-<os>-<seq>` cache entry, refusing one below the mark or one it
   cannot decode (§8.5);
3. merges its own deltas plus those of up to 20 completed trusted runs in retention with no merge
   marker (the **sweep**: merging is commutative and idempotent), adds its own marker, and prunes
   markers past retention and targets deleted at `HEAD`;
4. saves `kiln-lastpass-<os>-<seq+1>`: keys are immutable, so only one concurrent merge creates it
   (`actions/cache` only warns on a conflict, so the job restores the key and compares digests); a
   loser retries up to 5 times, then leaves its delta to the sweep;
5. uploads `lastpass-mark-<os>-<attempt>`.

**No concurrency group** (H-3): a group keeps one pending job and would drop merges; the immutable
key is the compare-and-swap (§9 notes the same for KILN00 §10.2). **Reading** (H-2): detect reads
the newest snapshot that passes the mark plus unmarked deltas of completed trusted runs (at most 20),
and ignores runs in progress. In the `head` group run `n` starts only after run `n − 1`, merge job
included, has completed.

**Trust**, as KILN00 §10.2: **accidents, not malice**. Pull-request runs cannot write `main`'s cache
scope, and the merge accepts only artefacts of runs the Actions API reports as trusted. Any workflow
on `main` can write that scope, including the 24 `deploy-*.yml`, so single writer is **by
convention, not enforcement** (round 5, M-1); merged test code has already run in the job producing a
delta, so a malicious merge could forge a pass. **No `workflow_run` writer remains**, so round 5's
M-1 (fork filters, `env:`-only interpolation, the writer's permissions, rulesets), M-2's ruleset half,
r5's `ci-ledger` branch and Q11 are moot.

### 8.5 Genesis, recovery and growth (round 5, M-2, L-5)

**Genesis.** `G` is the head of the last **successful** scheduled Linux full build if it lies within
the cap. Otherwise (today `2e447a8ef95` is 1,149 commits back) **everything builds once**: the next
Linux full build to complete after rollout writes the first records and its head is `G`; packages
that failed there are under the floor all the same, as #22497's red set. Until then, §8.2's rule.

**Corruption, rollback and force-push.** A snapshot that cannot be decoded or lies below the mark
makes the merge refuse to write, raise `::error::` and update one issue; detect uses §8.2's rule with
a warning. **Recovery is automatic re-genesis** at the next completed Linux full build: a fresh
snapshot at mark + 1 with the new `G`, plus the sweep of retained deltas. A rollback can only
**lower** watermarks, costing builds, not coverage; the mark is kept because KILN00 requires it and
the store is shared with action-key passes, where a rollback resurrects revoked passes. A record whose
revision is not on `HEAD`'s first-parent chain is ignored; if `G` is not on it, the run re-genesises.

**Growth.** A snapshot holds one record per (package or gate, OS) plus markers: about 5,600 packages
(KILN04 counts 5,555) × 3 OSes × about 250 bytes, about 4 MB, within KILN00's caps. Each merge saves
a cache entry; Actions evicts entries unused for 7 days and the least recently used past the quota.
**Pruning** drops markers and deleted packages from the newest snapshot; old snapshots age out of
the cache; nothing enters git history. The risk is that build caches under quota pressure evict the
newest snapshot, which reads as a rollback and triggers re-genesis; S-main-2 measures it.
**Retention:** deltas and marks 14 days (`build-plan` stays at 1); every artefact name and `run` field
carries `run_attempt`, because "Re-run failed jobs" keeps the run id.

### 8.6 Green, candidates and escapes (per package, per OS)

A package is **green** on an OS at its `lastpass` revision. **Candidates** (round 5, M-4):
classification never reads a stored decision (D9). It finds merge `m`'s pull request through
`GET /repos/{owner}/{repo}/commits/{sha}/pulls`, falling back to the squash title's `(#n)`, and
recomputes the decision with base tools from `merge-base(m^1, head)` over that base and
`refs/pull/<n>/head`; by §7.1 this is exactly the last pull-request run's decision. If it skipped `X`
on that OS, or any step cannot be done, `m` is a **candidate**. A **digest escape** is a package that
fails, **confirmed** (§8.7), in an uncut run after a candidate merge that skipped it; it revokes
cutoff. A **semantic escape** is a root or test-assembly failure, or a production report, after a
change whose contract and callers' tests passed; it adds vectors and revokes nothing. Lag: on Linux,
a catch-up run's queue time, or the next Linux full build past the cap; on macOS and Windows, a day
plus schedule lag, and those builds are red today (#22497).

### 8.7 Confirmation and bisection

Before bisecting, the failure must reproduce at the failing revision at least twice with the same
seed, and pass at the package's `lastpass` revision. Every bisection build uses the **failing run's
seed**, so an epoch rollover cannot bisect to the merge that crossed a week boundary (round 5, L-4).
Bisection covers **all** merges in between (about log₂(n) builds of one package); the culprit must
fail at itself and pass at its parent, each confirmed twice. It is a digest escape only if it is a
candidate; otherwise it is an ordinary break, a merge conflict or a flake. On macOS and Windows
bisection is capped at 8 builds; past the cap the escape is "unattributed", every candidate's contract
is revoked, and a human is asked.

### 8.8 Revocation, closure and re-enabling

**On detection**, a bot opens an auto-merge pull request adding the candidate contracts to
`code/specs/data/cutoff-revocations.json`; once bisection names a culprit, only its contract stays
revoked. **Closed** by a pinning vector or a revert, **and** the package passing in an uncut run on
that OS; never by disabling a test. A lesson is recorded. **Re-enabled** after the later of 14 days
and (10 implementation merges, or 60 days), **and** once the contract's closure is green on every OS.

### 8.9 Exposure and deploys

Cutoff continues for a contract until its revocation pull request merges (round 5, L-12), so Linux
escapes surface within a catch-up run plus that merge; macOS and Windows escapes wait for a cross-OS
build. The 24 `deploy-*.yml` workflows trigger on `push`, wait for no CI and build without testing,
so the escape procedure redeploys each affected site from its `lastpass` revision. Gating deploys is
Q6.

### 8.10 Contract laundering

Pull request 1 weakens a vector; pull request 2 changes behaviour under an unchanged digest. The
defence is VER36 §8: every edit to an existing vector is a weakening, which needs VER29 §5.3.1's
`Contract-Change-Accepted` trailer and `contract_regression_gate`; the consumer-vector path takes
three steps; and §8.8's clock applies.

## 9. Where this lives

`build-plan v2` gains, per package, the role, the four digests, the cutoff decision with its reason
and §4.5's result; per OS, `verify_set`; per merge, the §1.3 metrics. Pass records live in KILN00
§10's ledger (§8.4). **A note for the KILN lane:** KILN00 §10.2's per-OS group for `ledger-merge` keeps
one pending job and can drop merges; §8.4's compare-and-swap avoids that. A **successor to KILN08**
is needed (KILN08 "authorizes no … consumer cutoff"; KILN10 defers it): only verification
**verdicts** may be keyed on `I`, `D`, `S` or `V`, never output bytes. KILN00, KILN07, KILN08, KILN09
and KILN12 are not edited.

## 10. The extracted-surface fallback: not planned

Every reusable package gets a contract (O7). A package without one keeps today's closure. A revival
would need typed HIR or THIR over every target and `cfg`, item digests that include layout and
generic bodies, unknowns for Python dynamic access, and enforcement that does not exist today.

## 11. Known gaps

Undeclared performance and panics are not contract (VER36 §4.6). `unsafe`, reflection and
transmutes read past any surface (VER29 §8's reach pass is planned). O8: popular implementations will
have many roots, and blast radius grows honestly. The base-tool and pass-record defences are weak
against malice (§7.4, §8.4). Until #22499 merges, merges dropped from the pending queue are built by
no push run; until §8.3 lands, #22499's silent jump is live; until `main` is sharded, a large window
runs in one job. The Rust use check is unbuilt and its cost unmeasured, so Rust callers get no cutoff
until it exists. Runtime reads are bounded by a crude census until S-trace (§3.5).

## 12. Rollout

### 12.1 Choosing the cutoff pilot (owner decisions 9 and 11)

**The procedure**, run at `c6ac4484d17` over the 1,812 first-parent commits from 2026-11-17 08:07 to
2026-12-22 08:07 UTC, for every library in the Rust, Go, Python and TypeScript lanes. **API
callers** are dependents in the lane's metadata (Cargo `path` dependencies; `go.mod` requirements;
`pyproject` dependencies and BUILD `deps=`; `package.json` `file:` dependencies) whose non-comment
source names the package, split into normal and test-only, excluding its own implementations
(`vos.toml`) and test infrastructure. A **change** is a first-parent commit touching the package; it
is **cut-eligible** if it touches no direct dependency whose types appear in the package's public
signatures (a name imported from it occurs in `pub` or exported signature text; in Python every
imported dependency counts, since signatures are mostly unannotated). Also counted: cut-eligible
changes that touch a global input (workflows, root `Cargo.lock` or `Cargo.toml`, the build tool, the
Warrant generator). **Closure** is the reverse transitive dependents (normal and build; with dev).
**Coupling outside the metadata** is found with `git grep` for path and name: path literals,
`include*!`, `repository_inputs.go` rows, BUILD steps that run it, and shared formats or copied
fixtures (round 5, L-7). Thresholds: at least 3 callers and 5 cut-eligible changes; preferences: no
outside coupling, the smallest closure, a feasible use checker (§3.4). The scripts reproduce round
5's `nib-iir-compiler` and `hw-proof` numbers exactly.

**By lane.** 33 packages have at least 3 callers and 5 changes (23 Rust, 6 TypeScript, 3 Go, 1
Python).
- **Rust** (use check: a rustc driver, unbuilt, I13d). Every candidate meeting both thresholds is
  coupled outside Cargo: `warrant-ir` and `warrant-grammar` proof tests `include_str!` the sources of
  `hash-functions`, `gf256`, `wasm-leb128`, `arithmetic`, `logic-gates` and `ct-compare`;
  `repository_inputs.go` has rows for `board-vm-*`, `wasm-leb128`, `ct-compare`, `x25519` and
  `warrant-grammar`; build-tool tests read `game-clock` and `warrant-ir`. Most of their cut-eligible
  changes also touch the Warrant generator or `Cargo.lock`. `nib-iir-compiler` (decision 10): 6
  callers (3 / 3), but only **3 of 7** changes cut-eligible.
- **Go** (`go/types`, I9b: the most feasible). `parser` (42 callers, 7 of 10 cut-eligible) and
  `lexer` (3 of 5) are in the build closure of the build tool and `kiln`, so their every change is a
  global input (§7.2) and no trial; `riscv-simulator` has 1 of 5. **None.**
- **Python** (runtime projections; a static check is hard because of dynamic access). Only
  `test-bootstrap`, which is test infrastructure. **None.**
- **TypeScript** (the tsc compiler API plus runtime projections; needs I16). `logic-gates` and
  `grammar-tools`, with no outside coupling; BUILD chain-installs are the lane's install metadata.

**The top three. The owner chose `typescript/logic-gates` (decision 12, Q10).**

| Rank | Candidate | Lane; use checker | API callers (normal / test) | Cut-eligible / total changes (free of global inputs) | Closure, normal (with dev) | Public surface | Coupling outside metadata |
|---|---|---|---|---|---|---|---|
| 1 | **`typescript/logic-gates`** (recommended) | TypeScript; tsc API and projections | 10 (10 / 0) | 5 / 5 (4) | 26 (26), 5 of them programs | 54 exports; no foreign types | none |
| 2 | `typescript/grammar-tools` | TypeScript; tsc API and projections | 51 (51 / 0) | 5 / 6 (5) | 111 (117), 14 of them programs | 55 exports; `cli-builder` types | none |
| 3 | `rust/hw-proof` | Rust; rustc driver, unbuilt | 7 (6 / 1) | 9 / 9 (4) | 7 (7) | 336 public items | receipt format and fixture shared with `ca-assurance-report`; fix first |

**Why `logic-gates`.** No foreign types in its signatures, so every change is cut-eligible; the
smallest closure without outside coupling; no test-only callers, so no new test-assembly packages
(round 5, L-10; `hw-proof`'s one, `ingotg1-netlist`, has no dependents and can become one); and no
unbuilt driver. **Costs:** about one cut-eligible change a week, so 60 trials need pooling or the
historical analysis (Q5); two of its five changes were repository-wide test-runner migrations; the
TypeScript emitter (VER36 I16) moves ahead of the Rust work. `grammar-tools` gives more callers per
trial but a far larger closure; `hw-proof` the most trials, after the rustc driver and a coupling fix.

### 12.2 Slices

| Slice | What | Done when |
|---|---|---|
| **S-main** | #22499: the catch-up base (§8.2). | Merged; the extra coverage is shown on live runs. |
| **S-main-2** | Decision 11 (#22504): the watermark plan (§8.3), the `lastpass` ledger directory and merge job (§8.4), genesis and recovery (§8.5), and sharding `main`. **Entry:** #22507 merged. | The negative controls pass: a red streak over the cap names its packages and never drops them; a failed gate stays selected; run `n` starts before run `n − 1`'s merge would have finished and loses nothing; five concurrent merges all land; a duplicated delta changes nothing; a rolled-back snapshot is refused and re-genesis follows; the first run after rollout has a defined plan; a pull-request artefact is ignored. Per-run window cost and cache size are recorded. |
| **S-green** | `main` green (#22497). | A green Linux full build **and** a green cross-OS full build. |
| **S0** | KILN21 r6 and VER36 r5 approved; the pilot chosen (Q10). | Approved. |
| **S1** | Roles in metadata; rule checks in report-only mode; the ratchet baseline (§2.3); the runtime-read census; the share of global-input changes; `lexer`'s unused edge removed. | Every forbidden edge kind fails its negative control. |
| **S2a–c** | **Language pilot, SourceControl.** (a) A contract that mirrors today's shape: `ChangeSet`, `EverythingChanged`, `Limits`, 24 `Problem` codes, with a KILN19 amendment note; (b) the roughly 1,000 lines of port logic moved into an implementation, or into promises and vectors; (c) `simulated/` replaced by doubles. | (a) The generated interface compiles against `go/source-control-git`; (b) vectors and the CWE suite pass; (c) the build tool's tests use doubles. |
| **S3** | **The cutoff pilot, shadow mode.** Digests, views, the use check for the pilot's lane, the regeneration precondition, the §3.5 proxy, the mutation gate (VER36 I15) and the output classifier (I7), and the schedule-multiplier estimate (VER36 §4.2). **Entry:** S-green; the pilot approved; its closure green in 3 consecutive full builds on every OS. | Every §4.5 row is evaluated and reported for the pilot; the shadow criteria below hold. |
| **S4** | Cutoff on for the pilot. **Entry:** S3's, and every §4.5 row true for the pilot. | A contract addition leaves the callers' `V` unchanged and skips them. An implementation-only change verifies only `P`, its suites and its roots. A deliberate view-hole digest escape is caught by one catch-up run and exercises §8.6 to §8.8. |
| **S-trace** | Repository-wide traced reads (§3.5). | Traced read sets equal declared inputs for every package; the cost is measured. |
| **S5** | The lexer, in stages: mirror; codemods; the front-end move; the breaking changes. **Entry:** S-trace. | Per stage. |
| **S6** | Generated bridges replace the wasm wrappers, by ratchet. | Each bridge passes its vectors and the CWE suite. |

**Shadow criteria.** A trial is one pull request (mutants are not trials), supplemented by a
**historical analysis** of past pull requests touching the pilot; the bar is 60 trials, pooled (Q5).

Windows pull-request sharding proceeds in parallel.

## 13. Open questions for the owner

| # | Question | Recommendation |
|---|---|---|
| Q1 | **Exemptions.** Does test infrastructure exist under O7, including simulated hosts and CWE observers? May `sha256` hold a dual role (108 dev and 74 normal dependents)? | Yes to both; `sha256` keyed on full source, and outside the promise's scope. |
| Q2 | Retire `required_capabilities.json`? | VER36 Q1. |
| Q3 | CODEOWNERS for `ci.yml`, the build tool, vectors and roles? | Yes for `ci.yml`, the build tool and roles; vectors go through VER29's trailer gate. |
| Q4 | Claim wording. | **Answered** (decision 8). The scope is in §0.2. |
| Q5 | Parameters: 60 pooled trials; 3 green full builds; the 50-commit cap; 14-day delta retention; a 20-delta sweep; the 14-day / 10-merge / 60-day clock; an 8-build bisection cap on macOS and Windows. | Accept; revisit after S3. |
| Q6 | Deploy gating. | Accept the exposure for the pilot; gate once cutoff covers a deployed site's closure. |
| Q7 | Carry-forward. | **Answered** (decisions 9 and 11): the watermark of §8.3. |
| Q8 | Mosaic smoke crates as test assemblies (§2.1). | Accept. |
| Q9 | The artefact edge for bridges, and tool edges for non-roots, keyed on built output (§2.2 rule 2, §4.3)? | Accept. |
| Q10 | **Choose the cutoff pilot** from §12.1's top three: `typescript/logic-gates`, `typescript/grammar-tools` or `rust/hw-proof`. | **Decided (decision 12): `typescript/logic-gates`.** I16 moves ahead of I13. |
| Q11 | The `ci-ledger` branch and ruleset. | **Withdrawn**: decision 11 uses KILN00's ledger (§8.4). |

## 14. Review response

**Rounds 1 to 4** are mapped in r5's §14 (`655a199dbf9`). Their answers stand, except where round 5
superseded them: §8.3 and §8.4 are replaced, and the pilot is re-measured.

**Round 5** (on r5).

| Finding | Where answered |
|---|---|
| H-1 base chain; H-2 race with the writer | §8.3: no base, chain or hole; lag only adds work; §8.4: the merge is the run's last job, and detect reads unmerged deltas; §8.5 genesis; S-main-2 controls |
| H-3 no never-cancelled group; H-4 contradicts KILN00 §10.2 | §8.4: KILN00's ledger, format, trust and in-run merge; no group, compare-and-swap on cache keys, retry, sweep; mark outside the snapshot; §8.5; §9 note |
| M-1 `workflow_run` hardening; M-2 corruption, force-push, growth | §8.4: moot, no `workflow_run` writer and no `contents: write`; §8.5: refuse, alert, re-genesis, first-parent check, growth, pruning, eviction |
| M-3 hole as a near-full build; M-4 inexact recomputation | §8.3 cap per group, overflow named; §7.1 `merge-base` base, §8.6 commits→pulls mapping, "cannot recompute" is a candidate |
| M-5 generator id, transitive (e); M-6 idioms | §3.1; §3.4 type-obligation analysis and controls; VER36 §3.3 |
| M-7, M-8 | VER36 §5.7.2, §5.7.3, §7 |
| M-9 tool edges; M-10 tracing; M-12 eligibility | §4.3 and §2.2 rule 2; §3.5, S-trace, S5 entry; §4.5 (E1 to E12), referenced from §0.2, §3.3, §3.5, §4.1, §6, S3, S4 and VER36 I14 |
| M-11 pilot yield, Rust only | §12.1 re-measured in four lanes; Q10 |
| L-1, L-2; L-3; L-4; L-5; L-6 | §8.2 "proposed"; §8.1, S-main-2; VER36 §3.6; §8.3, §8.7, VER36 §4.3; §8.5; §8.3 |
| L-7; L-8; L-9; L-10; L-11; L-12 | §12.1; VER36 §5.7.3; D9; §12.1; §3.4, VER36 §3.3; §8.9 |
| INFO-1 to INFO-4 | superseded by the re-measurement; citations re-checked at `c6ac4484d17`; §8.1 |

## 15. Change record

- **r1** `f1c2c53d253` to **r5** `655a199dbf9`: see r5's §15.
- **r6** (this revision): §8.3 and §8.4 replaced by the per-package last-pass watermark in KILN00
  §10's ledger, merged in the same run (no base chain, holes, `workflow_run` writer or ledger
  branch); genesis, recovery and growth (§8.5); the eligibility predicate (§4.5); the generator id
  as a content digest, transitive whole-value projection and type-obligation view checks; tool edges
  on built output; S-trace and the pilot proxy; exact recomputation from `merge-base`; the bisection
  seed; #22499 marked proposed, #22507 added; the pilot re-measured in four lanes (Q10).
