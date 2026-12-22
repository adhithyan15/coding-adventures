# KILN21 — Rebuild only what can see the change

| | |
|---|---|
| **Status** | r5. Revised after adversarial review rounds 1 to 4 and the owner's decisions 1 to 9 of 2026-12-22. This is a specification only; nothing in it is implemented except where a rule is marked **today**. Earlier revisions: r1 `f1c2c53d253`, r2 `c71afe327e5`, r3 `123d8c052b2`, r4 `f100ed4f70f`. |
| **Owner** | The build-tool / Kiln lane. |
| **Applies to** | The Go build tool's change detection (`code/programs/go/build-tool`), the CI workflows that read its plan, and later a successor to KILN08 (§9). |
| **Companion** | [VER36](VER36-warrant-interfaces-and-contract-packages.md) r4 says what a contract *is*: Warrant source, generated interfaces, views, doubles, bridges, the test armory and the CWE suite. This spec owns what the *build* does with contracts. |
| **Related** | [VOS01](VOS01-component-contract-model.md), [VOS02](VOS02-interface-contracts-and-profile-linking.md), [VER29](VER29-layer-contract-linking.md) §5.3.1 and §11.2, [KILN18](KILN18-hermetic-verified-roadmap.md) §3.4, [KILN19](KILN19-source-control-port.md), [KILN04](KILN04-traced-read-sets.md), KILN08, KILN10, `build-plan-sharding.md`, `ci-gate-registry.md`, CLAUDE.md rules 16 to 19; pull request #22499 and issues #22497, #22504. |

Every rule is marked **today** (it exists, and the citation says where) or **planned**. A planned
check is never reported as a pass. Counts are from `origin/main` at `21f11a3cd44` unless a section
says otherwise; "review round N" marks a reviewer's count I did not repeat.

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
| After round 3 (decision 8) | **Make `main` green first** (#22497). The promise is "**cannot break any test above it**". The catch-up base is the last successful `main` run (amended by decision 9). The cutoff pilot is `vos-sched-contract` (replaced by decision 9). |
| After round 4 (decision 9) | **Choose the pilot by measured criteria**: at least 3 real API callers, at least 5 changes in 5 weeks, a small closure. The pick and its numbers return to the owner **before any work starts**. **Q7 is approved** (#22504): the base is the last **completed** `main` push run, and packages and gates that were planned but did not pass carry forward until they pass, kept in durable state with a single writer. |

The coordinator's technical calls, which the owner may revise: "green" is per package and per OS;
bridges get an artefact edge; test infrastructure is a role; Mosaic smoke crates are test assemblies
(§2.1).

### 0.2 The promise and its scope

> **An edit to a package that keeps its contract green cannot break any test above it.**

**Scope** (round 4, M-9). It holds for an implementation-only edit to a package `P` that has no
forbidden incoming edge, no build-time or tool edge and no untraced reader: no ratchet site names
`P` (§2.3), and the census of §2.2 rule 4 is complete for `P`.

For every other package the promise weakens to this: every test that can see the edit runs in the
same pull request, to the extent that the reverse closure is complete. Today's counterexamples: the
Mosaic smoke crates that link the lexer (§2.1); the 5 `grammar-tools` build-dependents; VOS tool
runs over `lexer`, `parser` and `sha256` (`repository_inputs.go`, `vosToolPaths`); `sha256`'s dual
role; runtime readers (§2.2 rule 4); every ratchet site.

**Why it holds in scope.** Callers' tests never link the real implementation (D2); they see only
their view and the doubles behind it.

**What it does not cover.** Roots' and test assemblies' own tests are above `P` and do run, and may
fail. That is intended: together with the contract suite (consumer vectors and the CWE suite,
VER36 §5.7), output-space coverage (VER36 §4.5) and production, they are what checks **shipped
behaviour**. §8.5 measures failures of each kind separately. Success is measured as coupling
(§1.3), not package count.

### 0.3 Decisions

| # | Decision | Section |
|---|---|---|
| D1 | Every reusable package is a contract plus one or more implementations, with no size threshold (O3, O7). Per lane, a contract is up to **three packages**: `-contract`, `-contract-doubles`, `-contract-armory`. | 2.1 |
| D2 | **The dependency rule.** Only composition roots depend on implementations. Nothing depends on a root except through an **artefact edge**. Cross-package reads are forbidden, except declared published data. | 2.2 |
| D3 | Callers' tests get generated doubles that vary every open dimension (O5, O6). This makes reliance visible, not impossible. | 5 |
| D4 | **Per-caller views.** `V(C, K)` digests a behaviour descriptor of what `C` can observe. Views are enforced, and whole-value operations count as using every field. A check that did not run makes `V` unknown. | 3.1, 3.4 |
| D5 | The digests `I`, `D`, `S` and `V` map onto the three packages and the caller's view. | 3.1 |
| D6 | Generated code is committed. The regeneration check is **required**: cut build jobs wait for it. | 3.2 |
| D7 | Swapping is one line at a root. A cross-language implementation is a generated bridge that passes the vectors and the CWE suite (O9). | 2.6 |
| D8 | `main` runs an **incremental catch-up build** on Linux (O12). **Today** (#22499) its base is the last successful run. **Planned** (Q7, #22504): the base is the last completed run, the unpassed remainder is carried forward, and no fallback skips a merge silently. | 8.2, 8.3 |
| D9 | Base-revision tools compute the cutoff decision from committed bytes. Roles and views are read from base. Cutoff decisions are **recomputed, never stored**. | 7, 8.4 |
| D10 | **The last-pass ledger** holds commutative per-run deltas in one durable store with one writer. It defends against accidents, not malice. | 8.4 |
| D11 | Escapes split into **digest escapes** (cutoff's error) and **semantic escapes** (the contract's weakness). | 1.3, 8.5 |
| D12 | **Pilots.** SourceControl for the language, in three steps. The cutoff pilot is chosen by the procedure of §12.1: `nib-iir-compiler` is recommended, **pending owner approval**. Both S-green and a green pilot closure are entry criteria. | 12 |
| D13 | r1's extracted-surface fallback is not planned. | 10 |

## 1. Why

### 1.1 The case that prompted this

Pull request #21934 (open) touched `rust/lexer`, `rust/parser`, `rust/grammar-tools` and the program
`code/programs/rust/grammar-tools`: a rewrite inside `grammar_lexer.rs` (+1,210, −373); **new public
items** in all three crates (snapshot, restore and `next_token_in_mode`; `token_source`,
`ResumableLexer` and `RelexStats`; `relex` and `parse_parser_grammar_with_relex`); and a changed
operation (`parse_parser_grammar` now refuses a relex section). Detect computed "4 packages changed,
985 affected". One unsharded Windows row built 879 packages and twice hit the 6-hour limit; the
VOS-core rule of `ci-gate-registry.md` forces that row, and the owner decided to amend it in the
parallel Windows-sharding work.

### 1.2 Coupling today

| Package | Direct dependents, build graph (round 2) | Transitive closure (round 2) | Build tool's selection (round 2) | Direct Cargo dependents |
|---|---:|---:|---:|---:|
| `rust/lexer` | 344 | 827 | 569 | 179 (175 normal, 4 dev) |
| `rust/parser` | 309 | 771 | 513 | 146 (143, 3) |
| `rust/grammar-tools` | 311 | 829 | 607 | 123 (121, 2), plus 5 build |
| `rust/sha256` | — | — | — | 182 (74 normal, 108 dev) |

The Cargo columns are computed from every `Cargo.toml` under `code/packages/rust` and
`code/programs/rust`. Cargo edges are not the whole coupling (round 4, H-5). For example,
`vos-sched-contract` has 7 Cargo dependents, but only its 3 implementations name its crate in Rust
source. Its other coupling is outside Cargo: `vos-manifest` reads its `contract.vos` and
`warrant/*.part` through `include_bytes!`; its BUILD runs the programs `vos-link` and
`vos-model-sat`; `repository_inputs.go` re-selects it on any change to `vosToolPaths`.

### 1.3 How coupling is measured (planned)

The build tool records these per merge, and a ratchet (KILN18 §3.4) keeps each from rising.

| Metric | Definition | Target |
|---|---|---|
| **Blast radius** of an internal change to `P` | the size of `verify_set` when only `P`'s implementation changes | `P`, its suites, and the roots that wire `P` |
| **Verification depth** | the longest path from a changed package to a member of `verify_set` | 1 for an implementation change; 1 per changed view for a contract change |
| **Edges onto implementations** | edges (test, build and tool edges included) from a non-root onto an implementation or an unclassified package with dependents, plus untraced cross-package reads | 0 |
| **Digest escapes** | a package that a cutoff decision skipped and that later fails, confirmed, in an uncut run (§8.5) | 0; any one revokes cutoff |
| **Semantic escapes** | a root or test-assembly failure, or a production report, after a change whose contract and callers' tests passed | measured, not gated; each adds a vector |

**Digest escapes** measure whether cutoff is sound. For an in-scope package (§0.2), an
implementation-only change cannot produce one, so they come only from a contract change with a hole
in a digest or in view enforcement, or from an incomplete reverse closure.

**Semantic escapes** measure the contract's strength. They come from O5, not from cutoff.

### 1.4 Why the rebuild is a symptom

Rebuilding every dependent is the only safe policy while a dependent may rely on anything a package
does (Hyrum's law). Cutoff, stopping at a boundary whose interface did not change, is unsound
without a second half: callers can reach only the contract, and what the contract leaves open
reaches them varied.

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

**Mosaic** (round 4, M-6). The 24 `code/packages/mosaic/*` smoke crates have Cargo **dev**
dependencies on the `mosmodel`, `moslayout` and `mosstyle` compiler libraries (22 crates each).
Some also depend on `mosaic-package-artifact-builder` (19) and on `mosaic-emit-*` crates (28 edges).
Their test binaries therefore link the real lexer and parser. They become **test assemblies**: they
depend on compilers only, and nothing depends on them. This corrects r4's "build-time consumers" and
decision 3's "Mosaic wrappers become generated bridges" (Q8).

**`sha256`'s dual role** (Q1). It has 182 direct dependents: 108 dev and 74 normal. It may also be
test infrastructure, because generated harnesses need it (VOS01 SH12). In that role it is keyed on
its full source digest, and its packages are outside the promise's scope (§0.2).

### 2.2 The dependency rule (planned)

1. **Only roots depend on implementations.** An application, assembly or test assembly may depend
   on an implementation or a bridge. An implementation's own test target may depend on it.
2. **Nothing depends on a root**, except through an **artefact edge**: a root may consume an
   assembly's *built output*, keyed on that output's digest (round 3, H-5). A **tool edge** is the
   build-time counterpart: a BUILD that runs a program, like `vos-sched-contract`'s BUILD running
   `vos-link` and `vos-model-sat`. Any package may have one, keyed on the program's full source
   digest like §4.3, and listed in metadata (round 4, H-5). Today `vos-model-sat` depends on the
   program `vos-link` as a library: a ratchet site.
3. **A `reference` implementation is an implementation.** VOS02 §3.1 calls it "an executable
   oracle"; that use is confined to roots.
4. **No cross-package reads.** No package reads a file in another package's directory by any route
   (`include*!`, `#[path]`, `build.rs`, runtime I/O, `importlib`, deep imports). The exception is a
   contract's **declared published data**. For example, `vos-sched-contract`'s `contract.vos` and
   `warrant/*.part` are published data: an edit to them re-verifies every declared reader.
   - **Census.** `include*!` (round 3): 430 sites in 161 Rust files, 179 sites in 76 files reaching
     another package. Runtime reads (round 4): 329 string-literal paths naming another package, in 55
     files across 12 crates, including `vos-link` (15 files), `ca-assurance-report` (9),
     `build-tool` (8) and `warrant-ir` (8). That is a crude upper bound. S1 replaces it with traced
     reads (§3.5).
   - **Shared directories.** Non-package directories (`code/specs`, `code/grammars`,
     `code/fixtures`) are repository inputs with declared consumers.
5. **Restricted packages.**
   - Only test targets may depend on `-contract-doubles`.
   - Only implementations' and bridges' test targets may depend on `-contract-armory`.
   - No root may depend on a negative-control fixture, enforced by a lint in VOS01 SH16's style.
6. **Role changes.** They need code-owner review (Q3), are counted by the ratchet, and are read from
   base (§3.6).

### 2.3 The ratchet (planned)

A committed baseline of **sites**, in KILN18 §3.4's shape, holds every edge that rules 1, 2, 4 or 5
forbid, and may only fall. It starts with `lexer`'s 179 Cargo edges; the cross-package reads of rule
4; `test-bootstrap`'s 4 normal edges (`warrant-grammar`, `ca-assurance-report`, `vos-link`,
`vos-capacity-probe`); the Mosaic dev edges until those crates are reclassified;
`vos-model-sat → vos-link`; and the VOS edges outside Cargo (round 4, H-5): `vosContractRow` and
`vosImplementationRow` over `vosToolPaths` in `repository_inputs.go`, `vos-link`'s
`tests/d171b_snapshot.rs` reading `code/packages/rust/vos-sched-rr` (no input row selects `vos-link`
when that changes: a selection gap today), and `vos-manifest`'s `include_bytes!` of
`vos-sched-contract` files. `rust/lexer`'s unused `directed-graph` dependency is removed in S1.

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

Swapping is one line at a root. A **bridge** is generated from the contract (VER36 §3.6). Its foreign
artefact is built by a lane-B **assembly**; the lane-A root consumes it through an artefact edge
keyed on its digest, and hands the loaded module to the bridge as an **injected capability handle**
(loading it is host authority, CLAUDE.md rule 17). A bridge passes lane A's vectors and the CWE suite
against the rebuilt artefact. The 45 wasm wrappers #21934 rebuilt are bridge candidates under the
ratchet.

## 3. Digests

### 3.1 The digests (planned)

Each digest is SHA-256 over a tag and the listed bytes. Base tools compute it (§7) from
**committed** files.

| Digest | Package | Covers | A change re-verifies |
|---|---|---|---|
| `I(K)` | `-contract` | canonical Warrant source; generated interfaces; digests of foreign items reachable from the surface (§4.4) | every implementation and bridge of `K`; every root and test assembly whose closure contains `K` |
| `D(K)` | `-contract-doubles` | the whole doubles package | its own checks (vectors against every double, sabotage controls); implementations and bridges of `K`, whose armory tests use doubles (round 4, L-3); roots' and test assemblies' test targets using the shim. **Not callers**: they see doubles only through `V`. |
| `S(K)` | `-contract-armory` | vectors, armory, CWE suite, copied consumer vectors, traced reads (§3.5) | every implementation and bridge of `K`, and the roots that wire them |
| `V(C, K)` | the caller's view | (a) the generated view code that `C` compiles against; (b) a canonical **behaviour descriptor** of the doubles, projected onto `C`'s viewed paths: each viewed operation's signature, the codes it may return, its open dimensions and its schedules, and a generator id per viewed field path, but **not** the doubles' code bytes (round 4, M-5); (c) the promises, codes and claims that constrain viewed items, projected onto them, but not vectors, which do not change what doubles do (INFO-4); (d) the full trait header; (e) for every record `T` that `C` uses whole (§3.4), `T`'s full field list and declared derives | `C`, compile and tests. Propagation continues only if `C`'s own `I` changed. |

**What makes `V` work.** Doubles are assembled by the shared runtime from per-(type, field) value
generators. Adding a field therefore changes no viewed descriptor. The hostile double draws per
**field path**. Generated view bytes are a **pure function** of `V`'s inputs. The doubles runtime is
a global input (§7.2).

**What "additions verify nobody" now means.** An added operation or type changes no existing `V`.
An added field changes `V` only for callers that use that record whole. An added case of a viewed
variant or enum changes `V` for every caller viewing it, because doubles can now return it (round 4,
L-6).

**Canonicalisation.** Comments and layout are removed from Warrant source; everything else is hashed
byte-exact.

### 3.2 Committed generated code, and the required regeneration check (planned)

Interfaces, views, doubles, armory and bridges are committed (the owner's answer). The
regeneration check is **required** (round 4, M-7). Base tools select it through a gate over every
contract and view source, the generator and every generated path. When it is selected, every **cut**
build job `needs` it, and a failure fails the required gate, so the pull request cannot merge. When it
is not selected, no regeneration input changed, and cutoff proceeds. Nothing is re-planned after
detect. Detect hashes committed bytes, so this is what stops source edits with stale generated code
from keeping `V` unchanged.

The precedent today is thin. `rust-grammar-regen-check` covers 7 packages in 4 families (macrooct,
nib, ruby, python), and `mosaic-grammar-regen-check` covers 3 more: **10 of 102** committed
`_grammar.rs` files. The Swift job records that "grammar-only edits map to no package, so the BUILD
guard never ran on the PR".

### 3.3 One digest per package, unknown otherwise

None of the three contract packages has `cfg` or Cargo features; the split keeps test code out of
production builds. A digest is **unknown** when an input cannot be computed, a lane has no generated
interface, a read is untraced, a base digest is missing, the contract or view is new at head, or the
view check did not run. Unknown is never "unchanged": it verifies the uncut closure.

### 3.4 Views are enforced, whole values included (planned; round 4, H-3)

VER36 §3.3 enforces views per lane: a type-aware use check in Rust (a rustc driver) and Go
(`go/types`); in TypeScript and Python the doubles return **runtime projections**, so an unviewed
access fails in `C`'s own tests.

**A whole-value operation on a contract record uses every field** (`T.*`): Rust `==`,
`assert_eq!`, `{:?}`, hashing and serde; Go `reflect.DeepEqual`, `==`, `%v` and `%+v`; TypeScript
`toEqual`, `JSON.stringify`, `Object.keys` and spread; Python `__eq__`, `asdict`, `repr` and `vars`.
Generated records get `PartialEq`, `Hash`, `Debug` or `Serialize` (and lane equivalents) **only when
the contract declares them**; using a declared derive views `T.*`.

**If the check did not run, `V` is unknown.** The negative controls are a caller using an undeclared
accessor, and a caller asserting equality on a record, followed by a field addition, which must be
verified.

### 3.5 Traced reads (planned; round 4, M-8)

A package is eligible for cutoff only once **every** package's reads of it are traced (KILN04;
KILN18 §4.1 level H1) and equal their declared inputs. Until then, every `repository_inputs.go` row
that names `P` counts as a read of `P`.

### 3.6 Roles and views are read from base (planned)

Roles, views and `vos.toml` are read at the base revision. Any role change in a pull request gives
that package's closure **no cutoff** in that run.

## 4. What a change verifies

### 4.1 The table (planned)

| What changed | `verify_set` |
|---|---|
| An implementation `P`, only | `P`; its armory, consumer vectors and CWE suite; every root and test assembly that wires `P`. This holds only **if** §4.5's conditions hold; otherwise `P`'s full reverse closure. |
| A lane-B implementation backing a bridge | the rebuilt artefact; every bridge backed by it, running lane A's vectors and CWE suite; roots consuming that artefact digest |
| `I(K)`, `D(K)`, `S(K)`, `V(C, K)` | §3.1 |
| A consumer vector of `C` targeting `K` | `K`'s armory, which receives the copy, and the implementations of `K` |
| Test infrastructure, or `sha256` in that role | its full reverse closure through test edges; no cutoff |
| A negative-control fixture | the armory test targets that use it |
| A build-time or tool edge | keyed on the full source digest of the package that runs; no cutoff (§4.3) |
| Declared published data | every declared reader |
| A global input (§7.2) | cutoff disabled for the run |
| Unknown; no role; a role changed in this pull request | the uncut closure |
| Files the pull request edits | always in the set |

### 4.2 #21934, stated honestly

None of this applies until the lexer is behind a contract (S5). Once it is:

**The new items** are in no existing view, so no existing caller's `V` changes. `parser` and the
`grammar-tools` program consume them in the same pull request and are verified because it edits them
(O2). **The rewrite** verifies the implementation, its suites, and its roots and test assemblies.
**`parse_parser_grammar`'s new refusal** changes `V` for callers whose view names that operation,
**if** the contract records it as a `rejects` clause or a code. Otherwise only the suites and the
roots see it, which is a semantic escape. **The 24 Mosaic test assemblies** run for every lexer or
parser change.

### 4.3 Build-time and tool execution

When `P` runs while `C` is built or checked, the edge is keyed on `P`'s full source digest.
Examples: the 5 `[build-dependencies]` on `grammar-tools`; `vos-sched-contract`'s BUILD running
`vos-link` and `vos-model-sat`; the VOS tool rows.

Generator output cutoff is deleted.

### 4.4 Re-exports and foreign items

A contract refers to another contract's type and never re-publishes it (VER04n OF2). `I` and `V`
include the digests of the foreign items they reach. A foreign item from a package without a
contract is digested as that package's full source, so its every change re-verifies.

### 4.5 "Nothing else can depend on `P`" is computed, not assumed

An implementation's `verify_set` is restricted to roots only when all three of these hold: the
ratchet holds no forbidden edge, build-time edge or tool edge onto `P`; every package's reads of `P`
are traced (§3.5); no repository-input row names `P`.

## 5. What cutoff claims

### 5.1 Soundness

> Skipping a caller is sound **to the extent that `V` covers what the caller's tests observe** and
> the reverse closure is complete.

For an in-scope `P` (§0.2), an implementation-only change loses no test signal. For a contract
change, soundness rests on `V` (§3.1) and enforcement (§3.4). Whether the real implementation matches
the doubles is the contract's strength, not cutoff's soundness. VER36 checks it with vectors against
every implementation, double and bridge; replay of `expect_real` scripts and root recordings;
output-space coverage; the mutation gate; and the CWE suite with external observers and reachability
witnesses (§5.7).

### 5.2 Open behaviour is varied

The contract decides every observable dimension. Doubles vary each open one from an injected seed.
Shims in roots' **test** targets re-scramble the real implementation's open dimensions; shipped code
never contains a shim. A seed-dependent failure is a reliance bug (VER36 §4.7).

### 5.3 Visibility, not impossibility

The claim is that **reliance on a declared-open dimension fails in the caller's own pull request**.
VER36 §4.6 maps the routes left open.

## 6. `verify_set` and the uncut sets

The plan gains `verify_set` **per OS**, beside `affected_packages` (as `platform_overrides` sits
**today**), which keeps the uncut closure. Only pull-request build jobs read `verify_set`. `cigates`
decisions, repository-input consumers, fixture seeds, prerequisite expansion, `main` pushes,
schedules and `workflow_dispatch` keep the uncut closure. Cutoff is turned off by `-force` and the
`ci-full-build` label (**today**, `build-plan-sharding.md`) and a `ci-no-cutoff` label (**planned**).
The plan records, per skipped package, the reason and the digests compared.

## 7. The trust root

### 7.1 Base tools decide only the cutoff

**Today** detect builds the build tool from the pull request's own checkout. **Planned:** the head
build tool computes the **uncut plan**; a build tool built from the **base** revision computes
**only the cutoff decision**, over committed bytes, and no head generator runs in detect. The
decision is a pure function of (base tools, base bytes, head bytes), so it can be **recomputed**
later (§8.4).

### 7.2 Global inputs disable cutoff

**The list** is what CI's build path executes: `.github/workflows/ci.yml` and the actions it uses;
the scripts it invokes, named explicitly; `mise.toml` and `toolchain-pins.json`; `ci-gates.json` and
the **non-package** paths its gates list (round 4, L-11); `.cargo/`, `code/.cargo/`,
`code/packages/rust/.cargo/`; the workspace `Cargo.toml`; the build tool, canonicaliser, Warrant
generator, doubles runtime and bridge generator; the revocation list. The 105 package and program
globs gates list (round 4) are **not** global; they select gates as package changes. A package's own
`BUILD` or `BUILD_<os>` disables cutoff for its closure.

**How often.** Of 362 first-parent commits touching Rust packages from 2026-11-22 to `21f11a3cd44`,
**122 (34%)** touched `code/packages/rust/Cargo.lock` (145 counting per-crate locks) and **167 (46%)**
touched r3's broader list. The share under the list above is **unmeasured**; S1 measures it.
Per-package `Cargo.lock` treatment (diffing resolved versions per package) is part of S3.

### 7.3 Missing evidence

A missing base digest, or a contract or view that is new at head, is unknown. An unreadable
revocation list means **every contract revoked**. A missing ledger entry is unknown (§8.4).

### 7.4 What this does not defend against

`pull_request` runs use the pull request's own `ci.yml`, which is not in `.github/CODEOWNERS`. Base
tools defend against accidents, **not** against a malicious pull request. The real control is
code-owner review (Q3).

## 8. The main catch-up build, the ledger and escapes

### 8.1 What exists today

**Pushes to `main`** run incremental detection on **Linux only**, unsharded (`entries = [LINUX]`),
with a 300-minute step timeout. Concurrency groups are separate for `head`, `schedule` and
`dispatch` (`ci.yml` line 79); a running `main` run is never cancelled, but only the newest waiting
run is kept (lines 78 to 83). Of the last 100 `push` runs (round 4, read 2026-12-22), 86 were
cancelled, 11 succeeded, 1 failed (in the Kiln sandbox gate, not a package) and 2 were in flight.
**Full builds:** Linux every 6 hours; macOS and Windows daily at 00:00 UTC. Since 2026-11-11, 6 of
113 scheduled runs succeeded, the last on **2026-11-28** (round 3); #22497 (open) tracks it, and the
owner made it top priority. The `build-plan` artefact is kept 1 day (`retention-days: 1`, line 912).
`main` received 1,515 first-parent commits from 2026-11-22 to 2026-12-22, about 50 a day.

### 8.2 The catch-up base, as shipped by #22499 (today)

**Today as of pull request #22499** (open and unmerged at `21f11a3cd44`; `main`'s rule once it
merges). The base is the head of the newest **successful** `main` push run of `ci.yml`, read from
the first page of 100 successful runs through the Actions API; `detect` gains `actions: read`. The
candidate must be 40 lowercase hex characters; present locally (after a bounded fetch if missing);
an ancestor of both `HEAD` and `github.event.before`; 1 to 50 first-parent commits behind `HEAD`;
and diffable with `GIT_NO_LAZY_FETCH=1`. Otherwise the step warns and falls back to `event.before`,
then `HEAD~1`; it never forces a full build. It prints only the range length, and **does not
shard**: adaptive sharding stays pull-request-only, so a lexer-sized range (about 985 packages) runs
in one job. Sharding `main` is a follow-up (S-main-2).

**The hazard** (round 4, H-1). A red streak holds the base while the range, rebuilt whole on every
run, grows. Past 50 commits the run falls back to `event.before`; its narrow closure usually passes,
its head becomes the next base, and the merges in between are **silently dropped** while the broken
package stays broken. Gates, rotating flakes (`rust/hnl-aig`, `lua/microbenchmark`), epoch rollover
and long runner outages stall the base the same way. Q7 removes this.

### 8.3 Carry-forward (planned, #22504; owner decision 9)

**The base** is the head of the last **completed, non-cancelled** `main` push run, successful or
not. A run is an **eligible base** only if its own base was eligible: the bases form a chain.
Scheduled and dispatched runs never become bases; they only write ledger deltas.

**The carried set** is what that run *planned* minus what *passed*: failed packages, packages
skipped behind a failed prerequisite, packages in shards that timed out or never ran, and **gate
jobs** selected but not passed. "Planned" is recomputed (§8.4); "passed" comes from the ledger. The
set is re-closed over `HEAD`'s graph, so deleted packages and gates drop out. A run builds
`closure(base..HEAD) ∪ carried`, so a persistently red package costs only its own closure.

**When the chain cannot be extended** (missing ledger data, a non-ancestor, a range over the cap of
50), the run falls back to `event.before` and records a **hole**: a `::warning::`, an auto-filed
issue listing the unbuilt range, and every package of the range's uncut closure recorded as **not
passed**, so it carries forward. **The invariant: no run advances the base past a merge whose closure
was neither built nor carried.**

Catch-up runs use `K = 3` (VER36 §4.2) and the epoch of `HEAD`'s committer date. A failure caused
only by an epoch change is a `reliance-bug`; it carries forward until it passes or is quarantined
(VER36 §4.7).

### 8.4 The ledger (planned; round 4, H-2)

It stores as little as possible.

**Cutoff decisions are never stored.** To know whether merge `m` skipped package `X` on OS `o`,
classification recomputes the decision with `m^1`'s base tools over `(m^1, m)`. While
`refs/pull/<n>/head` exists, it also recomputes over `(merge-base(m^1, head), head)`, which is what the
pull request's last run saw. Either one skipping `X` makes `m` a **candidate**. That errs toward
revocation, and needs no mapping from squash commits to pull-request runs.

**Last passes are stored as commutative deltas.** Each uncut `main` run (catch-up, scheduled,
full-build dispatch) uploads, per OS, the packages and gates that **passed** at the first-parent
index of its head, plus its effective base and any hole. Merging takes the maximum index per (package
or gate, OS). The merge is commutative and idempotent, so lost, duplicated or reordered runs cannot
corrupt it.

**Where it lives.** An orphan branch, `ci-ledger`, holds `snapshot/<os>.json` (compacted) and
`deltas/<run-id>.json`, pruned 30 days after compaction. Git keeps it durable, with no artefact
retention limit.

**The single writer** is `ci-ledger.yml`, triggered by `workflow_run` (completed) of `ci.yml`. A
`workflow_run` job runs the **default branch's** definition, so a pull request cannot change the
writer before it merges. The writer:

1. runs in its own never-cancelled concurrency group, `ci-ledger`, which serialises writes across
   the `head`, `schedule` and `dispatch` groups;
2. accepts only `main` runs with event `push`, `schedule` or `workflow_dispatch` whose head SHA is on
   `main`'s first-parent chain;
3. downloads that run's delta artefacts, validates their schema and bounds, merges them and pushes;
4. on a push race, re-reads the branch and re-applies, which is safe because merging commutes.

Only this job requests `contents: write`. A repository ruleset limits pushes to `ci-ledger` to GitHub
Actions (Q11). Rulesets cannot single out one workflow, so CODEOWNERS review of workflow files (Q3)
is the real control.

**The trust model.** `ci.yml` grants `contents: read` (line 86), and the writer ignores every
pull-request run. A pull request could still edit its own `ci.yml` to ask for more, which is the
§7.4 gap. Merged test code has already run in the job that uploads a delta, so a malicious merge
could forge "passed". The ledger defends against **accidents, not malice**.

**A missing or expired entry is unknown.** The package is not cut, nothing about it is classified,
and it carries forward.

### 8.5 Green, escapes and their kinds (per package, per OS)

A package is **green** on an OS at its last-pass revision in the ledger. A **digest escape** is a
package that fails, **confirmed** (§8.6), in an uncut run, after a candidate merge (§8.4) that skipped
it on that OS; it revokes cutoff. A **semantic escape** is a root or test-assembly failure, or a
production report, after a change whose contract and callers' tests passed; it adds vectors and
revokes nothing. Lag: on Linux, the catch-up run's queue time; on macOS and Windows, a day plus
schedule lag, and those builds are red today (#22497).

### 8.6 Confirmation and bisection (round 4, M-4)

Before bisecting, the failure must reproduce at the failing revision at least twice with the same
seed, and pass at the package's last-pass revision. Bisection runs over **all** merges in between
(about log₂(n) builds of one package). The culprit must fail at itself and pass at its parent, each
confirmed twice. It is a digest escape only if it is a candidate; otherwise it is an ordinary break,
a merge conflict or a flake. Bisection on macOS and Windows is capped at 8 builds per escape. Past
the cap the escape is "unattributed": every candidate's contract is revoked, and a human is asked.

### 8.7 Revocation, closure and re-enabling

**On detection**, a bot opens an auto-merge pull request adding the candidate contracts to
`code/specs/data/cutoff-revocations.json`. Until it merges, cutoff continues for them (round 4,
L-9), which is stated in §8.8. Once bisection names a culprit, only its contract stays revoked.
**Closed** by a pinning vector or a revert, **and** the package passing in an uncut run on that OS;
never by disabling a test. A lesson is recorded. **Re-enabled** after the later of 14 days and (10
implementation merges, or 60 days, whichever comes first), **and** once the contract's closure is
green on every OS.

### 8.8 Exposure and deploys

Linux escapes surface within a catch-up run, plus the time to merge the revocation pull request;
macOS and Windows escapes wait for a cross-OS build. The 24 `deploy-*.yml` workflows trigger on
`push`, wait for no CI and build without testing, so the escape procedure redeploys each affected
site from its last-pass revision. Gating deploys is Q6.

### 8.9 Contract laundering

Pull request 1 weakens a vector; pull request 2 changes behaviour under an unchanged digest. The
defence is VER36 §8: every edit to an existing vector is a weakening, which needs VER29 §5.3.1's
`Contract-Change-Accepted` trailer and `contract_regression_gate`; the consumer-vector path takes
three steps; and the clock of §8.7 applies.

## 9. Where this lives

`build-plan v2` gains, per package, the role, the four digests at base and head, and the cutoff
decision with its reason; per OS, `verify_set`; per merge, the §1.3 metrics. The ledger is
`ci-ledger.yml` plus the `ci-ledger` branch (§8.4). A **successor to KILN08** is needed: KILN08
"authorizes no … consumer cutoff", and KILN10 leaves "dependency cutoff" to separate work. In it, only
verification **verdicts** may be keyed on `I`, `D`, `S` or `V`; output bytes are always keyed on full
source. KILN07, KILN08, KILN09 and KILN12 are not edited.

## 10. The extracted-surface fallback: not planned

Every reusable package gets a contract (O7). A package without one keeps today's closure. A revival
would need typed HIR or THIR over every target and `cfg`, item digests that include layout and
generic bodies, unknowns for Python dynamic access, and enforcement that does not exist today.

## 11. Known gaps

Undeclared performance and panics are not contract (VER36 §4.6). `unsafe`, reflection and
transmutes read past any surface (VER29 §8's reach pass is planned). O8: popular implementations will
have many roots, and blast radius grows honestly. The base-tool and ledger defences are weak against
malice (§7.4, §8.4). Until #22499 merges and Q7 lands, the silent jump of §8.2 is live; until `main`
is sharded, a large range runs in one job. The Rust use check (a rustc driver) is unbuilt and its
cost unmeasured, so Rust callers get no cutoff until it exists. The runtime-read census is a crude
bound until S1 traces reads.

## 12. Rollout

### 12.1 Choosing the cutoff pilot (owner decision 9)

**The procedure.** Measure every library crate for at least **3 real API callers** (dependents whose
Rust source names the crate, excluding its own implementations); at least **5 changes**
(first-parent commits) in the last 5 weeks; a small closure (normal and build edges, and also with
dev edges); and **no coupling outside Cargo** (no `repository_inputs.go` row, no path literal in
another crate, no BUILD that runs it), or that coupling fixed first. Rank by closure. The top three
go to the owner, who approves **before any work starts**.

**Results** at `21f11a3cd44`, for 2026-11-17 to 2026-12-22: 23 crates meet the caller and change
thresholds. These are the three smallest closures with no coupling outside Cargo (other mentions of
them are comments only):

| Candidate | API callers (normal / dev) | Changes in 5 weeks | Closure, normal (with dev) | Public surface |
|---|---:|---:|---:|---|
| **`nib-iir-compiler`** (recommended) | 6 (3 / 3): `lang-aot`, `macronib-iir-compiler`, `nib-dap`; `intel4004-backend`, `jit-loader-macos`, `x86-simulator` | 7 | 3 (10) | 3 functions and `CompileError`; its signatures name `parser`, `nib-type-checker` and `interpreter-ir` types |
| `hw-proof` | 7 (6 / 1) | 9 | 7 (7) | 15+ public modules |
| `ingot4-netlist` | 6 (3 / 3) | 5 | 4 (13) | many generator functions |

Excluded: `lean-kernel` (5 callers, 8 changes, closure 1 (5)) is read by path from `pif-check` and
`pif-writer`; the `board-vm-*` crates have `repository_inputs.go` rows; `vos-sched-contract` has no
API callers outside its implementations (round 4, H-5).

**Why `nib-iir-compiler`:**

- Its surface is small, and it is changing now (7 commits, 2026-12-12 to 2026-12-21).
- Its three dev callers are test edges onto an implementation, which is exactly O5's case; they
  become IR vectors or test assemblies.
- Its foreign types exercise §4.4. A caller that views only `compile_source` does not see
  `GrammarASTNode`, but callers that view `compile_ast` re-verify on every `parser` change until
  `parser` has a contract.

`hw-proof` is the alternative if the owner prefers more normal callers to a smaller surface.

### 12.2 Slices

| Slice | What | Done when |
|---|---|---|
| **S-main** | #22499: the catch-up base (§8.2). | Merged, and the extra coverage is shown on live runs. |
| **S-main-2** | Q7 (#22504): the completed-run base chain, carry-forward with gates, holes as issues, the ledger writer (§8.3, §8.4); sharding `main`. | Negative controls pass: a red streak over the cap, followed by a green fallback, must not advance the base silently; a failed gate carries forward; a forged pull-request delta is ignored; a duplicated delta changes nothing. Range cost is recorded per run. |
| **S-green** | `main` green (#22497). | A green Linux full build **and** a green cross-OS full build. |
| **S0** | KILN21 r5 and VER36 r4 approved; the pilot approved. | Approved. |
| **S1** | Roles in metadata; rule checks in report-only mode; the ratchet baseline (§2.3); the traced-read and runtime-read census; the share of global-input changes measured; `lexer`'s unused edge removed. | Every forbidden edge kind fails its negative control. |
| **S2a–c** | **Language pilot, SourceControl.** (a) A contract that mirrors today's shape: `ChangeSet`, `EverythingChanged`, `Limits`, 24 `Problem` codes, with a KILN19 amendment note; (b) the roughly 1,000 lines of port logic moved into an implementation, or into promises and vectors; (c) `simulated/` replaced by doubles. | (a) The generated interface compiles against `go/source-control-git`; (b) vectors and the CWE suite pass; (c) the build tool's tests use doubles. |
| **S3** | **The cutoff pilot, shadow mode.** Digests, views and their enforcement, the regeneration precondition, per-package `Cargo.lock`, and the schedule-multiplier estimate (VER36 §4.2). **Entry criteria:** S-green done; the pilot approved; its closure green in 3 consecutive full builds on every OS. | The shadow criteria below hold. |
| **S4** | Cutoff on for the pilot. **Entry criteria:** S3's, re-checked. | A contract addition leaves the callers' `V` unchanged and skips them. An implementation-only change verifies only `P`, its suites and its roots. A deliberate view-hole digest escape is caught by one catch-up run and exercises §8.5 to §8.7. |
| **S5** | The lexer, in stages: mirror; codemods; the front-end move; the breaking changes. | Per stage. |
| **S6** | Generated bridges replace the wasm wrappers, by ratchet. | Each bridge passes its vectors and the CWE suite. |

**Shadow criteria.**

- A trial is one pull request; mutants are not trials.
- A **historical analysis** of past pull requests that touched the pilot supplements the trials.
- The recommended bar is 60 trials, pooled across the first contracts (Q5).

Windows pull-request sharding proceeds in parallel.

## 13. Open questions for the owner

| # | Question | Recommendation |
|---|---|---|
| Q1 | **Exemptions.** Does test infrastructure exist under O7, now including simulated hosts and CWE observers? May `sha256` hold a dual role (108 dev and 74 normal dependents)? | Yes to both; `sha256` keyed on full source, and outside the promise's scope. |
| Q2 | Retire `required_capabilities.json`? | VER36 Q1. |
| Q3 | CODEOWNERS for `ci.yml`, the build tool, `ci-ledger.yml`, vectors and roles? | Yes for `ci.yml`, the build tool, the ledger writer and roles; vectors go through VER29's trailer gate. |
| Q4 | Claim wording. | **Answered** (decision 8). The scope is in §0.2. |
| Q5 | Parameters: 60 pooled trials; 3 green full builds; a 50-commit cap; the 14-day / 10-merge / 60-day clock; an 8-build bisection cap on macOS and Windows. | Accept; revisit after S3. |
| Q6 | Deploy gating. | Accept the exposure for the pilot; gate once cutoff covers a deployed site's closure. |
| Q7 | Carry-forward. | **Answered** (decision 9, #22504). |
| Q8 | Mosaic smoke crates as test assemblies (§2.1). | Accept. |
| Q9 | The artefact edge for bridges, and tool edges for non-roots (§2.2 rule 2)? | Accept. |
| Q10 | **Approve the cutoff pilot**: `nib-iir-compiler`, `hw-proof` or `ingot4-netlist` (§12.1)? | `nib-iir-compiler`. |
| Q11 | The `ci-ledger` branch, its ruleset, and the writer's job-scoped `contents: write` (§8.4)? | Accept. |

## 14. Review response

**Rounds 1 and 2** (on r1 and r2).

| Findings | Where |
|---|---|
| Round 1: C1, C2; H1 to H10; M1 to M6; LOW | §5.1, §3.1, §4.2; §10, §4.4, §4.3, §7, §6, §8.9, §3.1, §9, §8, §12; §2.2, §3.4, §5.2, §3.3, §8.8; §1 |
| Round 2: C-1, C-2; H-1 to H-11; M-1 to M-10; L-1 to L-7 | §8.2, §4.2; §5.1, §7, §3, §4.5, §12, §2.2, §8.9; §12, §8.8, §3.1, §6, §3.3, §2.1; VER36 §4 to §11 |

**Round 3** (on r3).

| Findings | Where |
|---|---|
| C-1 | §8.5 to §8.7; S-green; S3 entry |
| H-1 to H-7 | O11, O12, §8.2; VER36 §5.7; §3.1; §3.4; §2.1; §2.2, §2.6; §12.1; §0.2, §1.3 |
| M-1 to M-12 | §2.5; VER36 §3.3; §2.1; VER36 §4; §8.9; §8.6, §8.7; §2.1; §3.2; §3.6; S2a–c; §7.2 |
| L-1, L-3, L-5, L-11; INFO | §2.2; §3.1; §2.2, §2.3; §7.1; S1 |

**Round 4** (on r4).

| Finding | Where answered |
|---|---|
| H-1 silent base jump | §8.2, which states the hazard; §8.3, the base chain, holes and the "never silently" invariant; S-main-2's negative control |
| H-2 ledger storage, writer and trust | §8.4: recompute rather than store; deltas; the `ci-ledger` branch; the `workflow_run` writer; trust; unknown entries; Q11 |
| H-3 whole-value operations | §3.4; §3.1 `V`(e); VER36 §3.3 |
| H-4 CWE observers | VER36 §5.7.3 |
| H-5 pilot, and coupling outside Cargo | §1.2, §2.2 rules 2 and 4, §2.3, §4.3, §12.1 (procedure, measured candidates), Q10 |
| M-1 #22499 accuracy | §8.1, §8.2 (guards, no sharding, today); S-main and S-main-2 |
| M-2 Q7 done properly | §8.3 (completed base, planned minus passed, gates, re-closure, missing data treated as a hole), decision 9 |
| M-4 flake confirmation; M-5 doubles' code bytes in `V` | §8.6; §3.1 `V`(b) behaviour descriptor and the restated additions claim |
| M-6 Mosaic test edges; M-7 regeneration sequencing; M-8 runtime reads | §2.1, §2.3, §4.2, Q8; §3.2, D6; §2.2 rule 4, §3.5, §4.5 |
| M-9 the promise's scope; M-10 S-green as an entry criterion | §0.2; D12, S3 and S4 entry criteria |
| M-11 to M-13 | VER36 §5.7, §7; §2.1 (test infrastructure) |
| L-1 shim never ships; L-3 `D` re-verifies implementations; L-6 new variant cases | §2.1, §2.4, §5.2; §3.1; §3.1 |
| L-9 revocation pull request; L-10 catch-up `K` and epoch; L-11 gates' package globs; L-13 Application row | §8.7; §8.3; §7.2; §2.1 |
| INFO-1 `sha256` 182; INFO-2 10 of 102; INFO-3 scheduled runs and the base; INFO-4 vectors in `V`; INFO-5 `vos-sched` churn | §1.2, §2.1; §3.2; §8.3 (only push runs are bases); §3.1 `V`(c); §12.1 |
| L-2, L-4, L-5, L-7, L-8, L-12, L-14 | VER36 §14 |

## 15. Change record

- **r1** (`f1c2c53d253`): extracted interfaces; perturbation. **r2** (`c71afe327e5`): contract
  packages, the dependency rule, doubles, base tools. **r3** (`123d8c052b2`): views, four digests,
  committed code, bridges. **r4** (`f100ed4f70f`): three packages, the redefined `V`, enforced views,
  the catch-up build, per-package green, the `vos-sched-contract` pilot.
- **r5** (this revision): the promise's scope; #22499 described as shipped, with its hazard; Q7
  carry-forward with a base chain and recorded holes; a ledger of commutative deltas on a
  single-writer `ci-ledger` branch, with cutoff decisions recomputed rather than stored; whole-value
  operations as `T.*`; `V` as a behaviour descriptor; the regeneration check as `needs`; traced reads
  for every reader and the runtime-read census; tool edges; Mosaic as test assemblies; flake
  confirmation and capped bisection; the measured pilot procedure (`nib-iir-compiler` recommended,
  pending owner approval); S-green as an entry criterion; corrected counts.
