# KILN21 — Rebuild only what can see the change

| | |
|---|---|
| **Status** | r7. Revised after adversarial review rounds 1 to 6 and the owner's decisions 1 to 13 of 2026-12-22. This is a specification only; nothing in it is implemented except where a rule is marked **today**. Earlier revisions: r1 `f1c2c53d253`, r2 `c71afe327e5`, r3 `123d8c052b2`, r4 `f100ed4f70f`, r5 `655a199dbf9`, r6 `8d7c6258ca0`. |
| **Owner** | The build-tool / Kiln lane. |
| **Applies to** | The Go build tool's change detection (`code/programs/go/build-tool`), the CI workflows that read its plan, and later a successor to KILN08 (§9). |
| **Companion** | [VER36](VER36-warrant-interfaces-and-contract-packages.md) r6 says what a contract *is*: Warrant source, generated interfaces, views, doubles, bridges, the test armory and the CWE suite. This spec owns what the *build* does with contracts. |
| **Related** | [KILN00](KILN00-kiln-build-system.md) §10 (the ledger library this spec reuses; §10.2 amended 2026-12-22 for §8.4), [VOS01](VOS01-component-contract-model.md), [VOS02](VOS02-interface-contracts-and-profile-linking.md), [VER29](VER29-layer-contract-linking.md) §5.3.1 and §11.2, [KILN18](KILN18-hermetic-verified-roadmap.md) §3.4, [KILN19](KILN19-source-control-port.md), [KILN04](KILN04-traced-read-sets.md), KILN08, KILN10, `build-plan-sharding.md`, `ci-gate-registry.md`, CLAUDE.md rules 16 to 19; pull requests #22499 and #22507; issues #22497 and #22504. |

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
| After r6 (decision 12) | **The cutoff pilot is `typescript/logic-gates`** (§12.1, Q10): 10 callers, closure 26, no foreign types. I16 (the TypeScript emitter and use check over the tsc API) moves ahead of the Rust I13 work. |
| After round 6 (decision 13) | **(a)** Keep `logic-gates`; an own-`BUILD` edit disables cutoff only when `I` changes (§7.2); yield re-verified in §12.1. **(b)** KILN00 §10.2 amended: other runs' artefacts are read only from `ci.yml` `push` or `schedule` runs at a head on `main`'s first-parent chain (§8.4). **(c)** Packages the watermark cannot confirm (red at genesis, no Linux work, SKIPPED-optional) are named in every run, not rebuilt every run; non-Linux packages take their own OS's watermark (§8.3). **(d)** During the pilot, a deploy triggered by a `logic-gates` change waits for its site's full closure test run (§8.9, Q6). |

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
| D8 | `main` runs an **incremental catch-up build** on Linux (O12). **Proposed** (#22499): its base is the last successful run. **Planned** (decisions 11 and 13, #22504): a per-package **watermark** over pass and attempt records replaces any run-level base; nothing is dropped silently. | 8.2, 8.3 |
| D9 | Base-revision tools compute the cutoff decision from committed bytes. Roles and views are read from base. Recorded decisions can only **add** escape candidates; classification recomputes them, assuming every per-run row true. | 7.1, 8.6 |
| D10 | **Pass and attempt records** use KILN00 §10's format and library in a **separate** store, merged by a job in the same run. They defend against accidents, not malice. | 8.4, 8.5 |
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
   M-9). Today `vos-model-sat` depends on the program `vos-link` as a library: a ratchet site. A
   lane's declared install of a package the installer may itself depend on (TypeScript `file:`
   chain-installs, `npm ci --prefix <dependency>`) is install metadata, not a tool edge (round 6,
   M-15); chain-installing an implementation from a non-root is a rule-1 edge.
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
`directed-graph` dependency, and the unused `file:` edges of `blas-library` and
`vendor-api-simulators` onto `typescript/logic-gates`, are removed in S1 (round 6, M-10).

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
a contract record to `any` or to a non-view interface, instantiating a type parameter with such a
type under a constraint that is not a view interface (`slices.Contains`, `maps.Equal`), using it as a
map key, or `==` on any composite containing it, views `T.*`. **TypeScript**: a projection is a
distinct generated type (`View<T, K>`); callers import only view factories, and every value of the
full type is non-projected, so `toEqual` on it views `T.*` (round 6, M-14). **Python** applies the
same rule by origin: a value not provably from a view factory is non-projected.
**Fallback:** what the analysis cannot resolve views `T.*`; an analysis that failed or did not run
makes `V` unknown. Negative controls: an undeclared accessor; `assert_eq!(vec, …)` and
`assert.Equal(t, rec, …)`, `slices.Contains` and a map key, each followed by a field addition; a
full-factory value under `toEqual`; a nested record gaining a field under a whole-value user.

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
holds. The build tool records each row's result per package in the plan, with the inputs of the
per-run rows E9 to E12: the revocation-list commit, the labels and the snapshot sequence (round 6,
M-7).

| # | Condition | Source | Until built |
|---|---|---|---|
| E1 | `K` has a generated contract in `C`'s lane; `I`, `D`, `S` and `V(C, K)` are all known at base and head | §3.1, §3.3, §7.3 | false |
| E2 | The view check ran for `C` in this run, including the type-obligation analysis | §3.4; VER36 §3.3 | false |
| E3 | Every reader of `K`'s packages is traced (S-trace), or, for the pilot, the proxy of §3.5 holds | §3.5 | false |
| E4 | The ratchet holds no forbidden, build-time or tool edge onto `K`'s packages (declared chain-installs excepted, §2.2 rule 2), and no repository-input row names them | §2.3 | per package |
| E5 | Every implementation of `K` passes the mutation gate: 95% overall, 80% per operation, 100% of CWE-tagged mutants | VER36 §7 (I15) | false |
| E6 | Output-space coverage: the hostile double can produce every recorded output class | VER36 §4.5 (I7) | false |
| E7 | Every implementation and bridge of `K` is conforming on that OS: armory and CWE suite green, nothing unproven without a non-claim | VER36 §5.7.3 | false |
| E8 | If the regeneration check is selected, every cut job `needs` it | §3.2 | false |
| E9 | No global input changed; no role changed; roles and views were read from base | §7.2, §3.6 | per run |
| E10 | `K` is not revoked, and the revocation list is readable | §7.3, §8.8 | per run |
| E11 | The run is a pull-request run, without `-force`, `ci-full-build` or `ci-no-cutoff` | §6 | per run |
| E12 | `K`'s closure is green on every OS (§8.6), and S-green holds; an unreadable ledger makes this false | §8.6, §12.2 | false |
| E13 | The base-revision tools built and computed the decision (§7.1) | §7.1 | false |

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
cutoff decision**, over committed bytes, and the plan records the base SHA. Rows E1 to E8 and E13
are a pure function of (base tools, base bytes, head bytes); the per-run rows E9 to E12 are not, so
the plan records their inputs and classification over-approximates them (§8.6; round 6, M-7).

### 7.2 Global inputs disable cutoff

**The list** is what CI's build path executes: `.github/workflows/ci.yml` and the actions it uses;
the scripts it invokes, named explicitly; `mise.toml` and `toolchain-pins.json`; `ci-gates.json` and
the **non-package** paths its gates list (round 4, L-11); `.cargo/`, `code/.cargo/`,
`code/packages/rust/.cargo/`; the workspace `Cargo.toml`; the build tool **and its build closure**,
and the files it reads while planning (`code/BUILD-EXEMPTIONS`); the canonicaliser, the Warrant
generator, the doubles runtime and the bridge generator; the revocation list. The 105 package and
program globs gates list (round 4) are **not** global; they select gates as package changes.

**A package's own `BUILD` or `BUILD_<os>`** (decision 13a) is an implementation edit of that package,
cut like a code edit (test-runner and command-only edits included), unless `I` of a contract it
implements changes in the same pull request; then it disables cutoff for its closure. This fits
generated, uncommitted BUILD files.

**How often.** 34% of first-parent commits touching Rust packages touched `Cargo.lock` (round 5); the
share under this list is measured in S1, per-package `Cargo.lock` treatment is part of S3, and §12.1
counts it per pilot candidate.

### 7.3 Missing evidence

A missing base digest, or a contract or view that is new at head, is unknown. An unreadable
revocation list means **every contract revoked**. An unreadable pass ledger makes E12 false, so no
cutoff, and puts the `main` catch-up on §8.2's rule (§8.5; round 6, M-6).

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
2026-12-21 03:46 was still queued a day later. The last successful scheduled run is from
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
this base; §8.4 names the guards that apply to record revisions, and this rule, with its range
guards, is the fallback when the ledger cannot be read (§8.5).

### 8.3 The watermark (planned; #22504; decisions 9, 11 and 13)

`idx(r)` is the first-parent index of `r` on `HEAD`'s first-parent chain, defined only when `r` is on
it. Only **uncut** runs that are **trusted** (§8.4) write records: catch-up runs and scheduled
full builds. Per target `X` (a package or a gate; round 6, L-5) and OS, such a run writes a **pass**
record when `X` passed, and an **attempt** record when it planned `X` and `X` did not pass (failed,
skipped behind a failed dependency, or SKIPPED-optional); a cancelled or timed-out job writes
neither. `lastpass(X, os)` and `lastattempt(X, os)` are the greatest `idx` over those records whose
revision passes §8.4's checks; `seen = max(lastpass, lastattempt)`, undefined if both are. A
catch-up run at `HEAD` plans, on Linux, over the targets with Linux work:

```text
selected = { X : seen(X) undefined }
         ∪ { X : X in rclosure_HEAD(map(diff(max(seen(X), HEAD~50), HEAD))) }
```

- **`map`** is detect's full file-to-target mapping, repository-input rows and non-package
  triggers included (round 6, L-9).
- **Grouping.** Targets are grouped by `seen` value `L`; each group costs one `git diff` and one
  reverse closure, and selection is **membership** in it (round 5, L-6).
- **The cap** (decision 7, Q5). A group's window is `(max(L, HEAD~50), HEAD]`, so a run's work is
  bounded by 50 commits. A member touched only in `(L, HEAD~50]` is **awaiting the full build**,
  named in a `::warning::` and the step summary, until a Linux full build raises its watermark (round
  6, L-7); if none completes for 24 hours, the run raises an alert.
- **Unconfirmed targets** (decision 13c; round 6, H-1, M-8). A target with `lastattempt > lastpass`
  (red, blocked behind a red dependency, or SKIPPED-optional) is named, with the reason, in every
  run's `::warning::` and step summary until it passes. It is rebuilt only when a later merge
  touches its closure or a full build attempts it, never every run. A new target is built until it
  passes or is attempted.
- **No Linux work** (`platform_overrides`, or only another OS's `BUILD_<os>`). The target takes its
  watermark from its own OS's full build, and is named as awaiting that build while its closure has
  changed since.
- **Lag is fail-safe**: a late or lost record leaves `seen` too low, which adds work, or past the cap
  a name. Only a false record can raise it (§8.4, trust).
- **The invariant.** For every merge `m` after `G` and every `X` whose uncut closure `m` touches, on
  each OS where `X` has work: an uncut run passed `X` at or after `m`; or `X` is in the current plan;
  or `X` is named (unconfirmed by an attempt at or after `m`, or awaiting a full build). Nothing is
  dropped silently, at genesis and re-genesis included (§8.5).

There is no run-level base, chain or hole (round 5, H-1, H-2). Catch-up runs use `K = 3` and the
epoch of `HEAD`'s committer date, `HEAD` being VER36 §4.3's base for a `main` run (round 5, L-4); an
epoch-only failure is a `reliance-bug` and stays selected until it passes or is quarantined.

### 8.4 Pass and attempt records (planned; decisions 11 and 13; round 6, M-1 to M-5)

**The store is separate** from KILN00's action-key ledger: its own cache keys
`kiln-lastpass-<os>-<seq>`, mark and merge job. It uses KILN00 §10's record format, strict canonical
decoding and caps (§10.1), the trust rule as amended (§10.2), and `ledger.Merge` with
`MergeOptions.HighWater` (§10.5); no ledger branch, no `contents: write`. **A record** is a KILN00
`pass` record whose `key` is SHA-256 of a tag, the target and the OS. The tag is `kiln21-lastpass/1`
for a pass; `kiln21-attempt/1` for an attempt, which claims only that an uncut run planned the
target at `revision`; `kiln21-marker/1` for `genesis` and the merge markers (`run:<id>/<attempt>`,
suffixed `:rejected` for a quarantined delta). `revision` is the run's head; `run` is
`<run id>/<run attempt>`; `arch` is the runner's architecture and `kiln` is `kiln21/1` (round 6,
L-4); `at` is the revision's committer date. Compaction keeps the newest record per key by `at`, so a
later run at an older head does not lower a watermark; only committer-date skew can, costing a
rebuild (round 6, L-6). No tombstones are written: a pass at `r` stays true of `r`.

**Trusted runs** (decision 13b; KILN00 §10.2 as amended; round 6, M-5). A run is trusted if the
Actions API reports: `path` `.github/workflows/ci.yml`; `repository` and `head_repository` both this
repository; `event` `push` or `schedule`; `head_branch` the default branch; and `head_sha` on the
default branch's first-parent chain as the reader fetched it. Another run's artefacts are read only
once it has completed and is trusted. Anything else is ignored, including `workflow_dispatch`, which
therefore writes no records (round 6, L-15). A record's revision must be 40 lowercase hex characters, fetchable within
the bounded fetch, on `HEAD`'s first-parent chain and diffable with `GIT_NO_LAZY_FETCH=1`; #22499's
range and `event.before` guards apply only to §8.2's rule (round 6, M-1).

**Writing.** Each build shard of a trusted run uploads `lastpass-delta-<os>-<shard>-<attempt>`.
One `lastpass-merge` job in the **same run** `needs` every shard and runs `if: always()` on `push`
and `schedule` runs of the default branch, with `contents: read` and `actions: read`. It merges every
OS on one pinned Linux image, with one literal cache `path` and `enableCrossOsArchive: false`, so all
mergers share one cache version (round 6, M-4). Per OS it:

1. reads the **mark** `M`, the largest `<seq>` in the names of `lastpass-mark-<os>-<seq>` artefacts
   of the 20 newest trusted runs;
2. restores exactly `kiln-lastpass-<os>-<M>`, refusing a miss or an undecodable entry (§8.5);
3. takes its own deltas and the **sweep**, the deltas of up to 20 trusted runs that have no
   marker in the snapshot, oldest first. It validates each run's delta **separately**: an invalid one
   gets a `:rejected` marker and an `::error::`, and the rest continue (round 6, M-3). It merges them
   in **one** call (`MergeOptions` extended to take several deltas), so `seq =
   ledger.NewestSequence(out) = M + 1`; writes a marker for **every** run merged; and prunes markers
   older than retention plus 2 days, and targets deleted at the newest first-parent head (round 6,
   M-2, L-8);
4. saves `kiln-lastpass-<os>-<seq>`, then restores that exact key and compares digests. Its own
   digest: it **won**. Another digest: it lost, and restarts at step 3 from that entry. A miss
   (reserved but uncommitted, or a failed save) means **busy**: it backs off and retries. After 5
   tries it gives up and leaves its deltas to the sweep;
5. uploads `lastpass-mark-<os>-<seq>` **only after winning**, so a failed save publishes no mark.

There is no concurrency group: one keeps a single pending job and would drop merges (§9). **Reading**
(round 5, H-2): detect reads the mark, the snapshot at exactly that key, and the unmarked deltas of up
to 20 completed trusted runs, ignoring runs in progress. In the `head` group run `n` starts only
after run `n − 1`, merge job included, has completed. **API budget:** two run lists, about 20
artefact lists and the sweep's downloads per merge, about 125 calls a run with detect: a quarter of
`GITHUB_TOKEN`'s 1,000 an hour per repository at two runs an hour. A failed call is lag.

**Trust**, as KILN00 §10.2: **accidents, not malice**. Pull-request runs cannot write `main`'s cache
scope. Any workflow on `main` can, including the 24 `deploy-*.yml`, so single writer is **by
convention** (round 5, M-1), and a malicious merge could forge a pass. No `workflow_run` writer
remains, so r5's `ci-ledger` branch and Q11 are moot.

### 8.5 Genesis, recovery and growth (round 5, M-2, L-5; round 6, H-1)

**Genesis.** A **genesis candidate** is a `schedule` trusted run whose Linux plan was `-force`
and whose every Linux shard concluded `success` or `failure`; a cancelled, skipped or timed-out shard
disqualifies it, so a pending run dropped by its group is never `G`. `G` is the newest candidate
within the cap, or else (today the last success, `2e447a8ef95`, is 1,149 commits back) the first
after rollout. Its own records form the first snapshot, with a `genesis` marker: every target with
Linux work at `G` has a pass or an attempt record there, so there is **no floor**, and #22497's red
set is named, as unconfirmed, in every run. Until `G` exists, §8.2's rule applies, and each run's
summary names the uncut closure of the merges that rule leaves unbuilt, or says it cannot compute it.

**Corruption, rollback and force-push.** A snapshot missing at the mark, undecodable or below it
makes the merge refuse to write, raise `::error::` and update one issue; detect uses §8.2's rule with
the same naming. **Recovery is automatic re-genesis** at the next genesis candidate: a fresh snapshot
at mark + 1 from its records, plus the sweep of retained deltas. A target red there is unconfirmed,
never covered. For this store a rollback only lowers watermarks, costing builds; the mark is kept
(decision 11) to detect eviction and rollback. A record whose revision is not on `HEAD`'s
first-parent chain is ignored; if the `genesis` marker's is not, the merge re-genesises.

**Growth.** A snapshot holds one record per (target, OS, kind) plus markers: about 5,600 packages
(KILN04 counts 5,555) × 250 bytes, about 1.4 MB per OS, within KILN00's caps. Each merge saves a Linux
entry, the cross-OS build two more: about 100 MB a day, 0.7 GB under Actions' 7-day eviction of unused
entries, 7% of the 10 GB quota (round 6, L-16); deleting superseded entries would need `actions:
write`. Nothing enters git history. Quota pressure from build caches can evict the newest snapshot,
forcing re-genesis; S-main-2 measures it. **Retention:** deltas and marks 14 days (`build-plan`
stays at 1); every artefact name and `run` field carries `run_attempt`, because "Re-run failed jobs"
keeps the run id.

### 8.6 Green, candidates and escapes (per package, per OS)

A package is **green** on an OS if it has a pass record there and the watermark at the newest `main`
head on that OS neither selects nor names it (round 6, M-6); E12, S3's entry and §8.8 use only this
definition. **Candidates** (round 5, M-4; round 6, M-7): classification finds merge `m`'s pull
request through `GET /repos/{owner}/{repo}/commits/{sha}/pulls`, falling back to the squash title's
`(#n)`, and recomputes the decision with base tools from `merge-base(m^1, head)` over that base and
`refs/pull/<n>/head`, with **every per-run row assumed true** (E2, E5 to E7, E9 to E12), an
over-approximation. The candidates are the union of that and any decision recorded in the plan,
which can only add. If either skipped `X` on that OS, or any step cannot be done, `m` is a
**candidate**. A **digest escape** is a package that fails, **confirmed** (§8.7), in an uncut run after a candidate merge that skipped it; it revokes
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
and (10 implementation merges, or 60 days), **and** once the contract's closure is green (§8.6) on
every OS.

### 8.9 Exposure and deploys

Cutoff continues for a contract until its revocation pull request merges (round 5, L-12), so Linux
escapes surface within a catch-up run plus that merge; macOS and Windows escapes wait for a cross-OS
build. The 24 `deploy-*.yml` workflows trigger on `push`, wait for no CI and build without testing,
so the escape procedure redeploys each affected site from its `lastpass` revision.

**During the pilot** (decision 13d; round 6, M-11), five of them deploy sites in `logic-gates`'
closure: `deploy-logic-gates`, `deploy-arithmetic`, `deploy-eniac`, `deploy-unix-history` (path
literals) and `deploy-busicom` (through `code/packages/typescript/**`). When a push touches
`logic-gates` or its contract packages, each first tests its site root's whole dependency closure,
uncut, at that head, and deploys only if it passes; S3 adds the contract packages to their path
triggers. Cutoff never shortens a deploy. Beyond the pilot, Q6.

### 8.10 Contract laundering

Pull request 1 weakens a vector; pull request 2 changes behaviour under an unchanged digest. The
defence is VER36 §8: every edit to an existing vector is a weakening, which needs VER29 §5.3.1's
`Contract-Change-Accepted` trailer and `contract_regression_gate`; the consumer-vector path takes
three steps; and §8.8's clock applies.

## 9. Where this lives

`build-plan v2` gains, per package, the role, the four digests, the cutoff decision with its reason
and §4.5's result with the per-run inputs; per OS, `verify_set`; per merge, the §1.3 metrics. Pass
and attempt records use KILN00 §10's format and library in a separate store (§8.4). KILN00 §10.2
carries a dated amendment (2026-12-22) admitting other runs' artefacts from trusted runs only. **A note
for the KILN lane:** KILN00 §10.2's per-OS group for `ledger-merge` keeps one pending job and can
drop merges; §8.4's compare-and-swap avoids that. A **successor to KILN08**
is needed (KILN08 "authorizes no … consumer cutoff"; KILN10 defers it): only verification
**verdicts** may be keyed on `I`, `D`, `S` or `V`, never output bytes. KILN07, KILN08, KILN09 and
KILN12 are not edited; KILN00 only by the §10.2 note.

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
runs in one job. Rust callers get no cutoff until the rustc use check exists. Runtime reads are
bounded by a crude census until S-trace (§3.5).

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
imported dependency counts, since signatures are mostly unannotated), and does not edit the
package's own `BUILD` while changing its public surface (§7.2, decision 13a). In brackets: those
that also touch no global input (§7.2), the real trials. **Closure** is the reverse transitive
dependents (normal and build; with dev). **Coupling outside the metadata** is found with `git grep`
for path and name: path literals in code and in workflows, `include*!`, `repository_inputs.go`
rows, BUILD steps that run it, and shared formats or copied fixtures (round 5, L-7; round 6, M-11).
Thresholds: at least 3 callers and 5 cut-eligible changes; preferences: no outside coupling, the
smallest closure, a feasible use checker (§3.4). The counting scripts are not committed yet (round
6, L-14: deferred to S1).

**By lane.** 33 packages have at least 3 callers and 5 changes (23 Rust, 6 TypeScript, 3 Go, 1
Python).
- **Rust** (a rustc driver, unbuilt, I13d). Every candidate meeting both thresholds is coupled
  outside Cargo (`warrant-*` proof tests `include_str!` their sources; `repository_inputs.go` rows;
  build-tool tests), and most cut-eligible changes also touch the Warrant generator or `Cargo.lock`.
  `nib-iir-compiler` (decision 10) has **3 of 7**.
- **Go** (`go/types`, I9b: the most feasible). `parser` (42 callers, 7 of 10 cut-eligible) and
  `lexer` (3 of 5) are in the build closure of the build tool and `kiln`, so their every change is a
  global input (§7.2) and no trial; `riscv-simulator` has 1 of 5. **None.**
- **Python** (runtime projections; a static check is hard because of dynamic access). Only
  `test-bootstrap`, which is test infrastructure. **None.**
- **TypeScript** (the tsc compiler API plus generated view types; VER36 I16a to I16d).
  `logic-gates` and `grammar-tools`, coupled outside metadata only through deploy workflows;
  chain-installs are install metadata (§2.2 rule 2).

**The top three, re-verified with `git` under decision 13a. The owner chose `typescript/logic-gates`
(decisions 12 and 13a, Q10).**

| Rank | Candidate | Lane; use checker | API callers (normal / test) | Cut-eligible / total changes (free of global inputs) | Closure, normal (with dev) | Public surface | Coupling outside metadata |
|---|---|---|---|---|---|---|---|
| 1 | **`typescript/logic-gates`** (chosen) | TypeScript; tsc API and view types | 10 (10 / 0), 4 of them programs | 4 / 5 (3) | 26 (26), 5 of them programs | 41 names through `index.ts`; no foreign types | five deploy workflows (§8.9) |
| 2 | `typescript/grammar-tools` | TypeScript; tsc API and view types | 51 (51 / 0) | 5 / 6 (5) | 111 (117), 13 of them programs | 55 exports; `cli-builder` types | deploy workflows, not censused |
| 3 | `rust/hw-proof` | Rust; rustc driver, unbuilt | 7 (6 / 1) | 8 / 9 (4) | 7 (7) | 336 public items | receipt format and fixture shared with `ca-assurance-report`; fix first |

**`logic-gates`' five changes** (round 6, M-9). `81ab9b2a1e5` (#20651) edits only `BUILD`, and
`02f582bee2f` (#20738) `BUILD` and tests; neither changes `I`, so both are cut like code edits, but
#20738 also edits `code/BUILD-EXEMPTIONS` and the build tool's tests, global inputs. `e369dc36f73`
edits `BUILD` and exports `MAX_NAME_LENGTH` and `InternalGateError`, so it disables cutoff.
`3f9dc938ae7` (three exports, new width and select rejections) and `a0f8cdd97bf` (rejects `-0`)
change `V` only for callers viewing the affected operations, if recorded as `rejects`. Of
`grammar-tools`' six, `3b788ac732a` also edits `cli-builder`; of `hw-proof`'s nine, `3f140f3902b`
edits `BUILD` and its surface.

**Why `logic-gates`.** No foreign types in its signatures; a small closure; no test-only callers, so
no new test-assembly packages (round 5, L-10); no unbuilt driver. **Costs:** 3 trials in 5 weeks,
about 0.6 a week, so 60 trials need pooling or the historical analysis (Q5); its closure must first
move onto the contract (S3a); its contract is fully determined truth tables, so it exercises views and
cutoff but little variation (round 6, INFO-5); the TypeScript lane (VER36 I16a to I16d) moves ahead of the
Rust work. `grammar-tools` gives more trials (5) but a far larger closure; `hw-proof` 4, after the
rustc driver and a coupling fix.

### 12.2 Slices

| Slice | What | Done when |
|---|---|---|
| **S-main** | #22499: the catch-up base (§8.2). | Merged; the extra coverage is shown on live runs. |
| **S-main-2** | Decisions 11 and 13 (#22504): the watermark plan (§8.3), the separate store, `MergeOptions` over several deltas and the merge job (§8.4), genesis and recovery (§8.5), and sharding `main`. **Entry:** #22507 merged. | The negative controls pass: a red streak over the cap names its packages and never drops them; a failed gate is named until it passes; a red, SKIPPED-optional or non-Linux package is named and not rebuilt every run; run `n` starts before run `n − 1`'s merge would have finished and loses nothing; five concurrent merges all land; 25 unmerged runs land within two merges; a duplicated delta changes nothing; a corrupt delta is quarantined and the others land; a failed save publishes no mark; a rolled-back snapshot is refused and re-genesis follows; re-genesis while a package is red keeps it named; a cancelled scheduled run is never `G`; the first run after rollout has a defined plan; artefacts of pull-request, `workflow_dispatch` and other workflows' runs are ignored. Per-run window cost, API calls and cache size are recorded. |
| **S-green** | `main` green (#22497). | A green Linux full build **and** a green cross-OS full build. |
| **S0** | KILN21 r7 and VER36 r6 approved; the pilot chosen (Q10); S3a estimated. | Approved. |
| **S1** | Roles in metadata; rule checks in report-only mode; the ratchet baseline (§2.3); the runtime-read census; the share of global-input changes; the unused edges of §2.3 removed; §12.1's counting scripts committed. | Every forbidden edge kind fails its negative control. |
| **S2a–c** | **Language pilot, SourceControl.** (a) A contract that mirrors today's shape: `ChangeSet`, `EverythingChanged`, `Limits`, 24 `Problem` codes, with a KILN19 amendment note; (b) the roughly 1,000 lines of port logic moved into an implementation, or into promises and vectors; (c) `simulated/` replaced by doubles. | (a) The generated interface compiles against `go/source-control-git`; (b) vectors and the CWE suite pass; (c) the build tool's tests use doubles. |
| **S3** | **The cutoff pilot, shadow mode.** Digests, views, the use check for the pilot's lane, the regeneration precondition, the §3.5 proxy, the mutation gate (VER36 I15) and the output classifier (I7), the schedule-multiplier measurement (VER36 §4.2), and the contract packages in the five deploy triggers with §8.9's deploy gate. **Entry:** S-green; the pilot approved; its closure green (§8.6) on every OS at the heads of 3 consecutive full builds. | Every §4.5 row is evaluated and reported for the pilot; the shadow criteria below hold. |
| **S3a** | **Move the pilot's closure onto the contract** (round 6, M-10), by ratchet: a codemod of the 6 non-root callers and the 15 further non-root closure packages onto `logic-gates-contract`; gate implementations injected from the 5 programs down through `arithmetic` (rule 16), a public-API change; chain-installs of `-contract`; message-text assertions moved to codes (VER36 §2.4). | E4 holds for `logic-gates`. |
| **S4** | Cutoff on for the pilot. **Entry:** S3's and S3a's, the multiplier measured, and every §4.5 row true for the pilot. | A contract addition leaves the callers' `V` unchanged and skips them. An implementation-only change verifies only `P`, its suites and its roots. A deliberate view-hole digest escape is caught by one catch-up run and exercises §8.6 to §8.8. |
| **S-trace** | Repository-wide traced reads (§3.5). | Traced read sets equal declared inputs for every package; the cost is measured. |
| **S5** | The lexer, in stages: mirror; codemods; the front-end move; the breaking changes. **Entry:** S-trace. | Per stage. |
| **S6** | Generated bridges replace the wasm wrappers, by ratchet. | Each bridge passes its vectors and the CWE suite. |

**Shadow criteria.** A trial is one pull request (mutants are not trials), supplemented by a
**historical analysis** of past pull requests touching the pilot; the bar is 60 trials, pooled (Q5).
At `logic-gates`' 0.6 trials a week the historical analysis carries most of the bar.

Windows pull-request sharding proceeds in parallel.

## 13. Open questions for the owner

| # | Question | Recommendation |
|---|---|---|
| Q1 | **Exemptions.** Does test infrastructure exist under O7, including simulated hosts and CWE observers? May `sha256` hold a dual role (108 dev and 74 normal dependents)? | Yes to both; `sha256` keyed on full source, and outside the promise's scope. |
| Q2 | Retire `required_capabilities.json`? | VER36 Q1. |
| Q3 | CODEOWNERS for `ci.yml`, the build tool, vectors and roles? | Yes for `ci.yml`, the build tool and roles; vectors go through VER29's trailer gate. |
| Q4 | Claim wording. | **Answered** (decision 8). The scope is in §0.2. |
| Q5 | Parameters: 60 pooled trials; 3 green full builds; the 50-commit cap; 14-day delta retention, markers kept 2 days longer; a 20-run sweep and mark window; 5 save retries; the 14-day / 10-merge / 60-day clock; an 8-build bisection cap on macOS and Windows. | Accept; revisit after S3. |
| Q6 | Deploy gating. | **Decided for the pilot** (decision 13d, §8.9). After it: gate every deploy whose site's closure cutoff covers. |
| Q7 | Carry-forward. | **Answered** (decisions 9 and 11): the watermark of §8.3. |
| Q8 | Mosaic smoke crates as test assemblies (§2.1). | Accept. |
| Q9 | The artefact edge for bridges, and tool edges for non-roots, keyed on built output (§2.2 rule 2, §4.3)? | Accept. |
| Q10 | **Choose the cutoff pilot.** | **Decided** (decisions 12 and 13a): `typescript/logic-gates`, with §7.2's narrowed `BUILD` rule. |
| Q11 | The `ci-ledger` branch and ruleset. | **Withdrawn**: decision 11 uses KILN00's ledger library (§8.4). |
| Q12 | Floor, red packages, deploys, KILN00's trust rule (round 6, Part E). | **Decided** (decision 13): §8.3, §8.5, §8.9, KILN00 §10.2. |
| Q13 | **New.** Decision 13a disables cutoff when an own-`BUILD` edit comes with any change to `I`, additions included, so `e369dc36f73` (a `tsc` command added to `BUILD`, plus two new exports) is not cut and `logic-gates` has 3 trials in 5 weeks, not 4. Should a command-only `BUILD` edit whose `I` change only adds items follow §3.1 instead (additions verify nobody)? | Keep the rule as written until S3's shadow data; it is the conservative reading. |

## 14. Review response

**Rounds 1 to 5** are mapped in r5's and r6's §14 (`655a199dbf9`, `8d7c6258ca0`). Their answers stand,
except that §8.3 to §8.5 now use attempt records and no floor, and §12.1 is re-verified.

**Round 6** (on r6; VER36 §14 maps its own findings).

| Finding | Where answered |
|---|---|
| H-1 genesis floor covers red packages | §8.3 attempt records and unconfirmed targets; §8.5 genesis candidates, no floor, naming under §8.2's rule; S-main-2 controls |
| M-1 guards; M-2 sweep markers; M-3 one bad delta; M-4 compare-and-swap | §8.4: the revision checks and §8.2; a marker per merged run, oldest first, retention + 2 days; per-run validation and quarantine in one `Merge` call; exact-key restore, busy, mark only after winning, one image and path, `seq` defined; S-main-2 controls |
| M-5 KILN00 §10.2, predicate, mark discovery, budget, store | KILN00 §10.2 amendment (decision 13b); §8.4: separate store, the trusted-run predicate, the mark in the artefact name, API budget; §9 |
| M-6 vacuous green; M-7 inexact recomputation | §8.6 definition, used by E12, §7.3, S3 and §8.8; §4.5 records per-run inputs, §7.1, §8.6 over-approximation and union, D9 |
| M-8 no Linux work, SKIPPED-optional, new red packages | §8.3 attempt records and the own-OS watermark (decision 13c) |
| M-9 pilot yield; M-10 closure migration; M-11 deploys | §7.2 narrowed `BUILD` rule (13a), §12.1 re-verified, Q13; S3a, S4 entry, §2.3; §8.9 (13d), §12.1 census, S3, Q6 |
| M-12 to M-14; M-15 TypeScript lane | VER36 §5.7.3, §5.7.4 and §3.3, and §3.4 here; §2.2 rule 2 and E4 here, VER36 §2.4, §3.3 and §11 |
| L-1, L-4 to L-10, L-13, L-15, L-16 | status lines; §8.4; §8.3; §8.3 and §8.4; §8.3; §8.4; §8.3; E13; §12.1; §8.4; §8.5 |
| L-2, L-3, L-11, L-12 | VER36 §8; VER36 §4.2 and S3, S4 here; VER36 §3.3; VER36 §5.7.3 |
| INFO-2, INFO-4, INFO-5 | §8.1; §12.1 |

**Deferred.** L-14: the counting scripts, and why 4 of the 6 TypeScript candidates were dropped, come
with S1; the round-5 scripts were not kept. INFO-1: #22504's body is updated when S-main-2 starts.

## 15. Change record

- **r1** `f1c2c53d253` to **r6** `8d7c6258ca0`: see r6's §15.
- **r7** (this revision): attempt records replace the genesis floor; genesis candidates; the own-OS
  watermark; a separate store, a trusted-run predicate (KILN00 §10.2 amended), per-delta validation,
  sweep markers, exact compare-and-swap; one green; over-approximated recomputation; the narrowed `BUILD` rule and a
  re-verified pilot; S3a; pilot deploy gating; chain-installs exempt; Go generics, TS view types.
