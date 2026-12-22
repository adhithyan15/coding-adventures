# KILN21 — Rebuild only what can see the change

| | |
|---|---|
| **Status** | r4. Revised after adversarial review rounds 1 to 3 and the owner's decisions 1 to 8 of 2026-12-22. This is a specification only; nothing in it is implemented. Earlier revisions: r1 `f1c2c53d253`, r2 `c71afe327e5`, r3 `123d8c052b2`. |
| **Owner** | The build-tool / Kiln lane. |
| **Applies to** | The Go build tool's change detection (`code/programs/go/build-tool`), the CI workflows that read its plan, and later a successor to KILN08 (§9.2). |
| **Companion** | [VER36](VER36-warrant-interfaces-and-contract-packages.md) r3 says what a contract *is*: Warrant source, generated interfaces, views, doubles, bridges, the test armory and the CWE suite. This spec owns what the *build* does with contracts. |
| **Related** | [VOS01](VOS01-component-contract-model.md) and [VOS02](VOS02-interface-contracts-and-profile-linking.md); [VER29](VER29-layer-contract-linking.md) §5.3.1 and §11.2; [KILN18](KILN18-hermetic-verified-roadmap.md) §3.4; [KILN19](KILN19-source-control-port.md); [KILN04](KILN04-traced-read-sets.md); KILN08; KILN10; `build-plan-sharding.md`; `ci-gate-registry.md`; CLAUDE.md rules 16 to 19. |

Every rule is marked **today** (it exists, and the citation says where) or **planned**. A planned
check is never reported as a pass. Counts are from `origin/main` at `21f11a3cd44` unless a section
says otherwise. Counts credited to "review round 3" were taken at `887928abd47`.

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

**The owner's answers.** After round 2: per-caller views, **adopt**; generated code, **commit it with
a regeneration check**; the safety net, **rely on the daily full build** (superseded by O12); pilots
SourceControl and directed-graph (the latter since replaced). After round 3 (decision 8): **make
`main` green first** (issue #22497); the cutoff pilot is **`vos-sched-contract`**; the promise is
"**cannot break any test above it**"; the catch-up base is the last **successful** `main` run. The
coordinator's technical calls, which the owner may revise: "green" is per package and per OS;
bridges get an artefact edge; test infrastructure is a role; Mosaic packages are build-time
consumers, not bridges.

### 0.2 The promise

> **An edit to a package that keeps its contract green cannot break any test above it.**

Why it holds: callers' tests never link the real implementation (D2). They see only their generated
view and the doubles behind it. So an implementation-only change changes nothing that those tests
observe.

What it does **not** promise is the behaviour of the shipped program above the package. That is
checked separately, by the contract suite (with consumer vectors and the CWE suite, VER36 §5.7),
output-space coverage (VER36 §4.5), roots' and test assemblies' integration tests, and production.
§8.3 measures failures of each kind separately. CI verifies only what can see an edit. Success is
measured as coupling (§1.3), not as package count.

### 0.3 Decisions

| # | Decision | Section |
|---|---|---|
| D1 | Every reusable package is a contract plus one or more implementations, with no size threshold (O3, O7). Per lane, a contract is published as up to **three packages**: `-contract`, `-contract-doubles` and `-contract-armory`. | 2.1 |
| D2 | **The dependency rule.** Only composition roots depend on implementations. Nothing depends on a root, except through an **artefact edge** to a built output. There are no cross-package reads. | 2.2 |
| D3 | Callers' tests get generated doubles that vary every open dimension (O5, O6). This makes reliance on open behaviour visible; it does not make it impossible. | 5 |
| D4 | **Per-caller views.** `V(C, K)` digests exactly what caller `C`'s compile and tests can observe of `K`. Views are enforced: a check that did not run makes `V` unknown. | 3.1, 3.4 |
| D5 | The digests `I`, `D`, `S` and `V` map one-to-one onto the three packages and the caller's view. | 3.1 |
| D6 | Generated code is committed. The regeneration check is a **required precondition**: a run's cutoff decisions are void unless it passed in that run. | 3.2 |
| D7 | Swapping an implementation is one line at a root. A cross-language implementation is a generated bridge that passes the same vectors and the CWE suite (O9). | 2.6 |
| D8 | `main` runs an **incremental catch-up build** on Linux (O12). Its range starts at the last successful `main` run. "Green", escapes, revocation and re-enabling are all **per package, per OS**. | 8 |
| D9 | Base-revision tools compute the cutoff decision from committed bytes. **Roles and views are read from base.** This defends against accidents, not against a malicious pull request. | 7 |
| D10 | Pilots: **SourceControl** for the language, split into three steps; **`vos-sched-contract`** for cutoff. Cutoff waits until the pilot's closure is green (§12). | 12 |
| D11 | Escapes are split into **digest escapes**, which are cutoff's error, and **semantic escapes**, which are the contract's weakness. | 1.3, 8.3 |
| D12 | r1's extracted-surface fallback is not planned. | 10 |

## 1. Why

### 1.1 The case that prompted this

Pull request #21934 (open) touched `rust/lexer`, `rust/parser`, `rust/grammar-tools` and the program
`code/programs/rust/grammar-tools`.

- **What changed.** A rewrite inside `grammar_lexer.rs` (+1,210, −373); **new public items** in all
  three crates (`lexer`: snapshot, restore, `next_token_in_mode`; `parser`: `pub mod token_source`,
  `ResumableLexer`, `RelexStats`; `grammar-tools`: `pub mod relex`,
  `parse_parser_grammar_with_relex`); and a changed operation: `parse_parser_grammar` now refuses a
  source with a relex section.
- **What detect computed:** "4 packages changed, 985 affected".
- **What Windows did.** The single Windows row built 879 packages (801 Rust crates, 45 wasm, 29 Mosaic
  and 4 others). It hit the 6-hour limit twice. That row is forced by the VOS-core rule of
  `ci-gate-registry.md`, which the owner decided to amend in the parallel Windows-sharding work.

### 1.2 Coupling today

| Package | Direct dependents, build graph | Transitive closure (round 2) | Build tool's selection (round 2) | Direct Cargo dependents |
|---|---:|---:|---:|---:|
| `rust/lexer` | 344 | 827 | 569 | 179 (175 normal, 4 dev) |
| `rust/parser` | 309 | 771 | 513 | 146 (143, 3) |
| `rust/grammar-tools` | 311 | 829 | 607 | 123 (121, 2), plus 5 build |
| `rust/directed-graph` | — | 426 normal, 760 with dev edges (round 3) | — | 18 |
| `rust/vos-sched-contract` | — | 4 normal | — | 7 (4 normal, 3 dev) |

The Cargo columns are computed from every `Cargo.toml` under `code/packages/rust` and
`code/programs/rust`. `lexer` has 186 `#[test]` functions. `vos-sched-contract`'s dependents are its
three implementations (`vos-sched-rr`, `vos-sched-fp-bitmap`, `vos-sched-any`), `vos-manifest`, and
the programs `vos-link`, `vos-capacity-probe` and `vos-model-sat`; only a program depends on a
scheduler implementation (`vos-capacity-probe` on `vos-sched-fp-bitmap`).

### 1.3 How coupling is measured (planned)

The build tool records these per merge, and a ratchet (KILN18 §3.4) keeps each from rising.

| Metric | Definition | Target |
|---|---|---|
| **Blast radius** of an internal change to `P` | the size of `verify_set` when only `P`'s implementation changes | `P`, its suites, and the roots that wire `P` |
| **Verification depth** | the longest path from a changed package to a member of `verify_set` | 1 for an implementation change; 1 per changed view for a contract change |
| **Edges onto implementations** | edges, test edges included, from a non-root onto an implementation, or onto an unclassified package that has dependents | 0 |
| **Digest escapes** | a package that a cutoff decision skipped and that later fails in an uncut run (§8.3) | 0; any one revokes cutoff |
| **Semantic escapes** | a root or test-assembly failure, or a `cutoff-escape` issue filed from production, after a change whose contract and callers' tests passed | measured, not gated; each adds a vector |

Digest escapes measure whether cutoff is sound. After an implementation-only change one is
impossible by construction (callers' tests link only doubles), so they can come only from a
contract change with a hole in a digest or in view enforcement. Semantic escapes measure the
contract's strength; O5 creates them, not cutoff.

### 1.4 Why the rebuild is a symptom

Rebuilding every dependent is the only safe policy while a dependent may rely on anything a package
does: error text, the order of a list, a file under `src/` (Hyrum's law). Cutoff, stopping at a
boundary whose interface did not change, is unsound without a second half: callers can reach only
the contract, and what the contract leaves open reaches them varied.

## 2. Packages and edges

### 2.1 Roles (planned)

Roles are recorded with VOS02's `vos.toml` schema (`kind`, `contract`), widened to the whole
repository (VER36 §9.2).

| Role | What it is | May depend on (every target, test and build edge included) | Depended on by |
|---|---|---|---|
| **Contract** (`<name>-contract`) | The generated interface, digest `I`. | Contracts | anyone |
| **Contract doubles** (`<name>-contract-doubles`) | Generated per-operation doubles and the conformance shim, digest `D` (VER36 §4). | Its contract; the doubles runtime | test targets and roots only |
| **Contract armory** (`<name>-contract-armory`) | The generated suite, vectors and CWE suite, digest `S` (VER36 §5). | Its contract and doubles | test targets of implementations and bridges only |
| **Implementation** | Realises a contract: VOS02 `production`, `reference` or `any`. | Contracts; test infrastructure and the armory, in test targets | roots; its own test target |
| **Bridge** | A generated implementation in lane A backed by an implementation in lane B (§2.6). | Contracts; an artefact edge, supplied as a capability | roots |
| **Application** | `code/programs/**`; it ships. | Anything except another root | nothing |
| **Assembly** | Wires implementations for shipping: a VOS02 profile, or a wasm or native module. | Anything except another root | artefact edges only |
| **Test assembly** | A root whose only purpose is integration tests with real implementations. | Anything except another root | nothing |
| **Test infrastructure** | `test-bootstrap` (121 direct dependents: 117 dev, 4 normal) and the doubles runtime. | Contracts, test infrastructure | test targets and doubles packages only |
| **Negative-control fixture** | A known-vulnerable or sabotaged subject that a generated test must fail, generated inside `-contract-armory` (VER36 §5.7.3). | Its contract | armory test targets only; **never a root** |

**Build-time consumers.** Mosaic component packages are ordinary packages with a build-time edge
(§4.3), not bridges and not roots. There are 24 under `code/packages/mosaic/*`. Their Cargo smoke
tests dev-depend on the `mosmodel`, `moslayout` and `mosstyle` compilers, which are built from the
lexer and parser, and the packages depend on one another. This corrects decision 3's wording,
"Mosaic wrappers become generated bridges" (round 3, M-8; Q8).

`sha256` may hold a **dual role** (Q1). It has 183 direct dependents: 108 dev and 75 normal. As an
implementation, test targets may also use it as test infrastructure, because generated harnesses
need it (VOS01 SH12). In that role it is keyed on its full source digest.

### 2.2 The dependency rule (planned)

1. **Only roots depend on implementations.** An application, assembly or test assembly may depend
   on an implementation or a bridge. An implementation's own test target may depend on it, to run
   its suites.
2. **Nothing depends on a root**, except through an **artefact edge**: a root may consume an
   assembly's *built output*, never its source, keyed on that output's digest (round 3, H-5). Today
   `code/programs/rust/vos-model-sat` depends on the program `vos-link`: a ratchet site.
3. **A `reference` implementation is an implementation.** VOS02 §3.1 calls it "an executable
   oracle"; under this rule that use is confined to roots.
4. **No cross-package reads.** No package reads a file in another package's directory, by any route
   (`include*!`, `#[path]`, `build.rs`, relative I/O, `importlib`, deep imports). The one exception
   is a contract's declared published data. This generalises VOS01 SH15 repository-wide. Round 3
   counted 430 `include*!` sites in 161 Rust files (multi-line calls included): 179 sites in 76
   files reach another package; the rest reach `code/specs` (147), `code/grammars` (100) and
   `code/fixtures` (4). Shared non-package directories are **repository inputs with declared
   consumers** (§3.5), not packages.
5. **Restricted packages.** Only test targets and roots may depend on `-contract-doubles`; only
   implementations' and bridges' test targets on `-contract-armory`; no root on a negative-control
   fixture (a lint in the style of VOS01 SH16).
6. **Role changes need review.** A change to a role needs code-owner review (Q3), is counted by the
   ratchet, and is read from base (§3.6).

### 2.3 The ratchet (planned)

A committed baseline of **sites**, in KILN18 §3.4's shape, holds every edge that rules 1, 2, 4 or 5
forbid. It may only fall. It starts with `lexer`'s 179 Cargo edges, the 179 cross-package reads,
`test-bootstrap`'s 4 normal edges (`warrant-grammar`, `ca-assurance-report`, and the programs
`vos-link` and `vos-capacity-probe`), and `vos-model-sat → vos-link`. `rust/lexer` also declares an unused `directed-graph` dependency, which is removed in S1.

### 2.4 What callers' tests get

Callers' tests get generated doubles from `-contract-doubles` (VER36 §4): a scriptable stub (`assume`
and `expect_real`), a spy, a mock and a hostile double. Real implementations are exercised by their
armory and by roots and test assemblies through a conformance shim.

### 2.5 Rust: generic view bounds

A Rust caller is **generic**, bounded by its view traits (`<L: LexView + ParseView>`); one profile
trait with associated types keeps parameter lists short, as VOS02 §5.1's spine does. **`&dyn` is
used only at a root, over the full trait**: a `&dyn ViewB` cannot be passed on as a `&dyn ViewC`,
but `<H: ViewB + ViewC>` composes (round 3, M-1). VOS class K contracts use a `no_std`, no-alloc,
no-`dyn` profile (VER36 §3.5). Costs: monomorphisation moves to roots; type parameters grow with
stack depth.

### 2.6 Swapping, and cross-language bridges (planned)

Swapping is one line at a root. A **bridge** is generated from the contract (VER36 §3.6); its foreign
artefact (say, the Rust lexer compiled to wasm) is built by a lane-B **assembly**. The lane-A root
consumes it through an artefact edge keyed on its digest and hands the loaded module to the bridge
as an **injected capability handle**, because loading it is host authority (CLAUDE.md rule 17). A
bridge passes lane A's vectors and the CWE suite against the rebuilt artefact (§4.1). The 45 wasm
wrappers #21934 rebuilt are hand-written bridge candidates under the ratchet; the Mosaic packages
are not bridges (§2.1).

## 3. Digests

### 3.1 The digests (planned)

Each digest is SHA-256 over a tag and the listed bytes. Base tools compute it (§7) from
**committed** files.

| Digest | Package | Covers | A change re-verifies |
|---|---|---|---|
| `I(K)` | `-contract` | Canonical Warrant source; every generated interface; digests of foreign items reachable from the surface (§4.4) | every implementation and bridge of `K`; every root and test assembly whose closure contains `K` |
| `D(K)` | `-contract-doubles` | The whole doubles package | the doubles package's own checks (vectors against every double, sabotage controls); roots and test assemblies using its shim. **Not callers**: they see doubles only through `V`. |
| `S(K)` | `-contract-armory` | Vectors, armory, CWE suite, registered consumer vectors, and every file the suite reads (traced, §3.5) | every implementation and bridge of `K`, and the roots that wire them |
| `V(C, K)` | the caller's view | (a) the generated view code `C` compiles against; (b) the generated **per-operation** double code and schedules for the operations and types in the view; (c) the promises, codes, claims and vectors that **constrain** viewed items, projected onto them; (d) the full trait header (generics, supertraits, object safety) | `C`, compile and tests. Propagation continues only if `C`'s own `I` changed. |

**What makes `V` work** (round 3, H-2): doubles are generated per operation; the hostile double draws
its random stream per **field path**, so an added field does not perturb existing draws; generated
view bytes are a **pure function of `V`'s inputs** (no contract-wide header, digest or generator
version, or every contract change would edit every caller's committed view); the shared doubles
runtime is a global input (§7.2).

**Canonicalisation.** Comments and layout are removed from Warrant source; everything else is hashed
byte-exact. A comment-only change is not special-cased: generated doc comments (CLAUDE.md rule 14)
change committed bytes (round 3, L-3; r3's "nothing but comments" row is deleted).

### 3.2 Committed generated code, and the required regeneration check (planned)

Interfaces, views, doubles, armory and bridges are committed (the owner's answer). The contract
regeneration check is a **required** job (round 3, M-9), selected by a gate over every contract and
view source, the generator, and every generated path in the three packages and in callers' view
modules. **A run's cutoff decisions are void unless it passed in the same run**; the PR build then
uses the uncut closure. Detect hashes committed bytes, so without this a pull request that edits
Warrant source without regenerating would keep `V` unchanged.

The precedent today is thin: `rust-grammar-regen-check` (`ci-gates.json`) covers the `_grammar.rs`
files of 7 packages (macrooct, nib, ruby, python) of 102 committed `_grammar.rs` files, and the
Swift job's description records that "grammar-only edits map to no package, so the BUILD guard
never ran on the PR".

### 3.3 One digest per package, unknown otherwise

None of the three contract packages has `cfg` or Cargo features (planned rule). Splitting the
doubles and armory out is what makes this possible (round 3, H-4): no test code ships in a
production build.

A digest is **unknown** when an input cannot be computed, a lane has no generated interface, a read
is untraced, a base digest is missing, the contract or view is new at head, or the view check did
not run (§3.4). Unknown is never "unchanged": it verifies the uncut closure.

### 3.4 Views are enforced (planned; round 3, H-3)

A shared record exposes every accessor. So a caller could call `change.kind()` while its view names
only `Change.path`, and it would be skipped when `kind` changed. VER36 §3.3 therefore enforces views
per lane: a type-aware use check in Rust (a rustc driver) and Go (`go/types`), projection types in
TypeScript, and runtime projections returned by the doubles in Python. The check computes the items `C` actually uses, and fails when they exceed `C`'s view. **If it did
not run, `V` is unknown.** A caller that uses an undeclared accessor is the negative control.

### 3.5 Traced reads (planned)

A suite, and every caller, is eligible for cutoff only once its reads are traced (KILN04; KILN18
§4.1 level H1) and equal its declared inputs. Today `repository_inputs.go` is hand-written.

### 3.6 Roles and views are read from base (planned; round 3, M-10)

Roles, views and `vos.toml` are read at the base revision. Any role change in a pull request,
including from unclassified to implementation, gives that package's closure **no cutoff** in that
run.

## 4. What a change verifies

### 4.1 The table (planned)

| What changed | `verify_set` |
|---|---|
| An implementation `P`, only | `P`; its armory, consumer vectors and CWE suite; every root and test assembly that wires `P`. This holds **if** the ratchet lists no forbidden edge onto `P` (§4.5); otherwise `P`'s full reverse closure. |
| A lane-B implementation `P` that backs a bridge | Rebuild the assembly's artefact. Every bridge backed by `P` runs lane A's vectors and CWE suite against it. Roots consuming that artefact digest are verified. |
| `I(K)` | §3.1 row `I` |
| `D(K)` | §3.1 row `D` |
| `S(K)` | §3.1 row `S` |
| `V(C, K)` | `C` |
| A consumer vector of `C` targeting `K` | the implementations of `K` and their suites |
| Test infrastructure (§2.1), or `sha256` in that role | its full reverse closure through test edges; no cutoff (round 3, M-3) |
| A negative-control fixture | the armory test targets that use it |
| A build-time edge: a `[build-dependencies]` entry, a proc-macro, a generator or compiler run during the build | keyed on the build-time package's full source digest; no cutoff (§4.3) |
| A global input (§7.2) | cutoff disabled for the run |
| Unknown; no role; a role changed in this pull request; the regeneration check not passed in this run | the uncut closure |
| Files the pull request edits | always in the set |

### 4.2 #21934, stated honestly

None of this applies until the lexer is behind a contract (S5). Once it is:

- **The new items** are in no existing view. Doubles are per operation and view bytes are pure, so
  no existing caller's `V` changes. `parser` and the `grammar-tools` program consume the new items
  in the same pull request, and are verified because the pull request edits them (O2).
- **The rewrite** inside `grammar_lexer.rs` verifies the implementation, its suites, and its roots
  and test assemblies.
- **`parse_parser_grammar`'s new refusal** changes `V` for callers whose view names that operation,
  **if** the contract records it as a `rejects` clause or a vector. If it does not, only the suites
  and roots see it: that is a semantic escape (§8.3).
- **The 24 Mosaic packages stay in the verify set** of every lexer or parser change. They are
  build-time consumers of compilers built from both (§4.3).

### 4.3 Build-time execution

When `P` runs while `C` is being built, the edge is keyed on `P`'s full source digest: for example
the 5 crates with `grammar-tools` as a `[build-dependency]`, and the Mosaic compiler edges.
Generator output cutoff is deleted; a generator change is a global input (§7.2).

### 4.4 Re-exports and foreign items

A contract refers to another contract's type; it never re-publishes it (VER04n OF2). Both `I` and
`V` include the digests of the foreign items they reach.

### 4.5 "Nothing else can depend on `P`" is computed, not assumed

`verify_set` for an implementation is its **actual** reverse closure. It is restricted to roots only
when the ratchet holds no forbidden edge onto `P` and no cross-package read of `P`'s files.

## 5. What cutoff claims

### 5.1 Soundness

> Skipping a caller is sound **to the extent that `V` covers what the caller's tests observe**.

After an implementation-only change, skipping loses no test signal: an uncut build would run the
same caller tests against the same doubles. After a contract change, soundness rests on `V`'s
definition (§3.1) and view enforcement (§3.4). Whether the real implementation does what the doubles
do is the contract's strength, not cutoff's soundness; VER36 carries five mechanisms:

1. vectors run against the real implementation and against every double and bridge;
2. `expect_real` scripts and recorded root runs replay against head;
3. output-space coverage;
4. the mutation gate, which counts CWE mutants too;
5. the CWE suite with negative controls (VER36 §5.7).

### 5.2 Open behaviour is varied

The contract decides every observable dimension. Doubles vary each open one from an injected seed;
roots' shims re-scramble the real implementation's. A seed-dependent failure is a reliance bug
(VER36 §4.7).

### 5.3 Visibility, not impossibility

This spec claims that **reliance on a declared-open dimension fails in the caller's own pull
request**. It does not claim that Hyrum's law is impossible. VER36 §4.6 maps the routes left open.

## 6. `verify_set` and the uncut sets

The plan gains `verify_set` **per OS**, beside each OS's `affected_packages` (as the per-OS
`platform_overrides` sit **today**); `affected_packages` keeps the uncut closure. Only PR build jobs
read `verify_set`. Every `cigates` decision (`internal/cigates`, `ci-gates.json`), repository-input
consumers, fixture seeds, prerequisite expansion, `main` pushes (§8.2), schedules and
`workflow_dispatch` keep the uncut closure. Cutoff is turned off by `-force` and the `ci-full-build`
label (**today**, `build-plan-sharding.md`) and a `ci-no-cutoff` label (**planned**). The plan records, per skipped package, the reason and the digests compared. The Windows saving for a
lexer change depends on the amended VOS-core rule (§1.1). S3 measures it.

## 7. The trust root

### 7.1 Base tools decide only the cutoff

**Today** detect builds the build tool from the pull request's own checkout. **Planned:** the head
build tool still computes the **uncut plan**, so a pull request that changes planning logic is
planned by its own logic (round 3, L-11); a build tool built from the **base** revision computes
**only the cutoff decision**, over committed bytes, and no head generator runs in detect.

### 7.2 Global inputs disable cutoff (round 3, M-12)

**The list** is scoped to the files CI's build path executes: `.github/workflows/ci.yml` and the
actions it uses; the scripts it invokes, named explicitly (not `code/scripts/**`); `mise.toml`,
`toolchain-pins.json`, `ci-gates.json` and the shared paths its gates list; `.cargo/`,
`code/.cargo/`, `code/packages/rust/.cargo/`; the workspace `Cargo.toml`; the build tool,
canonicaliser, Warrant generator, doubles runtime and bridge generator; the revocation list. A
package's own `BUILD` or `BUILD_<os>` disables cutoff for that package's closure.

**How often.** Of 362 first-parent commits touching Rust packages from 2026-11-22 to `21f11a3cd44`,
**122 (34%)** touched `Cargo.lock` and **167 (46%)** touched r3's broader list (all of `.github/**`
and `code/scripts/**`). **Treating `Cargo.lock` per package is part of S3**, not left for later. The tool diffs resolved
versions per package, and only packages whose resolved closure changed count as changed. Every new
contract package also changes `Cargo.lock`.

### 7.3 Missing evidence

A missing base digest, or a contract or view new at head, is unknown. An unreadable revocation list
counts as **every contract revoked**.

### 7.4 What this does not defend against

`pull_request` runs use the pull request's own `ci.yml`, and `ci.yml` is not in `.github/CODEOWNERS`.
So base tools defend against accidents, **not** against a malicious pull request. The real control
is code-owner review (Q3).

## 8. The main catch-up build and per-package escapes

### 8.1 What exists today

- **Pushes to `main`** run incremental detection on **Linux only** (`entries = [LINUX]`). The base is
  `github.event.before` (`ci.yml`, `BEFORE_SHA`, line 223).
- **One concurrency group** never cancels a running `main` run, but GitHub keeps only the newest
  *waiting* run (`ci.yml` lines 78 to 81). Of the last 100 `push` runs, **87 were cancelled** (read
  2026-12-22). The newest diffs only `before..HEAD`, so dropped runs' merges are **never built on
  `main`**: a gap that exists today.
- **Full builds:** Linux every 6 hours; macOS and Windows daily at 00:00 UTC (`build-plan-sharding.md`,
  "Cross-OS daily full build").
- **Their health** (round 3, `gh run list`): 6 of 113 scheduled runs since 2026-11-11 succeeded, the
  last on **2026-11-28**; none of the last 40; the 2026-12-20 cross-OS run failed 21 of 79 jobs;
  scheduled runs start hours late. Issue **#22497** (open) tracks it; the owner made it top priority.
- **Merge rate:** 1,515 first-parent commits on `main` from 2026-11-22 to 2026-12-22, about 50 a day.
- **The `detect` job grants only `contents: read`** (`ci.yml` line 122).

### 8.2 The catch-up build (planned; O12)

This ships **now, as its own CI pull request**, separate from cutoff. It is planned until that pull
request merges, and **today** after.

| Aspect | Rule |
|---|---|
| **Base** | The head SHA of the last **successful** `push` run of `ci.yml` on `main`. It is read from the Actions API (`actions/workflows/ci.yml/runs`, `branch=main`, `event=push`, `status=success`). This adds `actions: read` to `detect`; no write token is needed. |
| **Why "successful"** | After a red run, a range starting there would omit the breaking merge. A package outside the new range would then show green while still broken. |
| **Guards** | The base must be an ancestor of `HEAD`, and the range must hold at most **50 commits** (about a day of merges). If the base is unreadable, not an ancestor, or over the cap, fall back to `event.before` and emit a workflow warning. Never use `-force`. |
| **Scope** | The **uncut** affected closure of `base..HEAD`, including everything cutoff skipped in those merges, plus `cigates` decisions as for `main` today. |
| **Sharding** | The existing adaptive PR sharding (`build-plan-sharding.md`, "Adaptive Linux pull-request pilot"), extended to `push`. |
| **Concurrency** | One run at a time. Waiting runs collapse to the newest, which is safe because the next run's base still precedes the dropped merges. |
| **OS** | Linux only. macOS and Windows escapes are left to the daily cross-OS build (§8.3). |
| **Cost** | The union of the range's affected sets, never the world. A lexer change alone is about 985 packages (#21934's detect). S-main measures the typical case. |
| **Attribution** | A failure lies in the range. With one merge, that merge is the culprit. With more, bisect (§8.4). |
| **Fallback cost** | A fallback range leaves earlier merges unverified on `main`. The per-package ledger (§8.3) records them, and the 6-hourly Linux full build covers them. |

**A known weakness.** If one package stays red, the last successful run stops advancing. Every
range then exceeds the cap and falls back. Q7 asks whether to carry failing packages forward
instead.

### 8.3 Green is per package, per OS (round 3, C-1)

- **The ledger.** The build tool records, per package and per OS, the last revision at which the
  package **passed in any uncut run**: a catch-up run, a Linux full build or a cross-OS full build.
  Each merge's recorded plan says what cutoff skipped, per OS. Both are kept as run artefacts (a
  planned format), never committed to `main`.
- **A digest escape** is a package that fails in an uncut run, where its last-pass revision on that
  OS is older than a merge whose plan skipped it on that OS. It is cutoff's error, and it revokes
  cutoff (§8.5).
- **A semantic escape** is a root or test-assembly failure, or a production report, after a change
  whose contract and callers' tests passed. It is the contract's weakness. It is filed, it adds a
  vector, and it does not revoke cutoff.
- **Lag:** on Linux, the catch-up run's queue time; on macOS and Windows, up to a day plus schedule
  lag.

### 8.4 Bisection (round 3, M-7)

- **Over all merges** between the package's last pass and the failing revision on that OS, not only
  those whose plans skipped it: about log₂(n) builds of that one package.
- **Classification.** The culprit is a digest escape only if its recorded plan skipped the package.
  Otherwise it is an ordinary break, a merge conflict or a flake, handled as today.
- A failure that reproduces only under a fresh seed is a `reliance-bug` (VER36 §4.7).

### 8.5 Revocation, closure and re-enabling, per package

- **On detection,** the contracts on candidate cut edges into the failing package are revoked
  (`code/specs/data/cutoff-revocations.json`, planned and committed). When bisection names one,
  only that one stays revoked. A `cutoff-escape` issue is filed.
- **Closed** by a vector that pins the behaviour, or a revert, **and** the failing package passing in
  an uncut run on that OS; never by disabling a test or exempting a caller. A lesson is recorded
  with `lessons.py`.
- **Re-enabled** after the later of 14 days and (10 merges changing an implementation of the
  contract, or 60 days, whichever comes first), **and** once the contract's closure has passed on
  every OS in its latest uncut run.

### 8.6 The exposure, stated plainly

- **How long a break can stay unseen.** Linux escapes surface within a catch-up run. macOS and
  Windows escapes can wait for a cross-OS build, and those are currently red (#22497).
- **Deploys don't wait for CI.** The 24 `deploy-*.yml` workflows trigger on `push`, none uses
  `workflow_run`, and they build without testing. A broken dependent can be deployed during the
  lag.
- **The escape procedure therefore redeploys** each affected site from the package's last-pass
  revision. Deploy gating is Q6.

### 8.7 Contract laundering

Pull request 1 weakens a vector; pull request 2 changes behaviour under an unchanged digest. The
defence is VER36 §8: any edit to an existing vector is a weakening, governed by VER29 §5.3.1's
`Contract-Change-Accepted` trailer and `contract_regression_gate`; the consumer-vector path has three
steps (round 3, M-6); and the revocation clock above applies.

## 9. Where this lives

- **`build-plan v2`** gains, per package: the role, the four digests at base and head, and the cutoff
  decision with its reason. It also gains `verify_set` per OS, and the coupling metrics per merge.
  The ledger of §8.3 reads these plans.
- **A successor to KILN08** is needed: KILN08 "authorizes no … consumer cutoff", and KILN10 leaves
  "dependency cutoff" to separate work. In it, only verification **verdicts** may be keyed on `I`,
  `D`, `S` or `V`; output bytes are always keyed on full source digests.
- KILN07, KILN08, KILN09 and KILN12 are not edited.

## 10. The extracted-surface fallback: not planned

Every reusable package gets a contract (O7); a package without one keeps today's full closure. A
revival would need what round 1 listed: typed HIR/THIR over every target and `cfg`, item digests
including layout and generic bodies, an unknown result for Python dynamic access, and enforcement
that does not exist today.

## 11. Known gaps

- **Undeclared performance and panics** are not part of the contract (VER36 §4.6).
- **`unsafe`, reflection and transmutes** read past any surface. VER29 §8's reach pass is planned.
- **O8.** Popular implementations will have many roots. The blast radius then grows honestly, and
  §1.3 shows it.
- **The base-tool defence is weak** against a malicious pull request (§7.4).
- **The catch-up build** leaves Windows and macOS to a daily build that is red today. A persistently
  red package stalls the catch-up base (§8.2).
- **The Rust use check** (a rustc driver) is unbuilt, and its cost is unmeasured. Rust callers get no
  cutoff until it exists.

## 12. Rollout

| Slice | What | Done when |
|---|---|---|
| **S-main** | The catch-up build (§8.2), as its own CI pull request, now. | Push runs read the last successful base. Negative controls pass: a non-ancestor base and an over-cap range each fall back with a warning. The range cost is recorded. |
| **S-green** | Make `main` green first: #22497, the owner's top priority. | The scheduled full build passes. |
| **S0** | KILN21 r4 and VER36 r3 approved. | Approved. |
| **S1** | Roles in metadata; the rule and cross-package-read checks in report-only mode; the ratchet baseline (§2.3); `lexer`'s unused `directed-graph` edge removed. | Every forbidden edge kind fails its negative control. |
| **S2a** | **Language pilot, SourceControl:** a contract that mirrors `go/source-control`'s shape today, including `ChangeSet`, `EverythingChanged`, `Limits` and the 24 `Problem` codes at their current values. Moving KILN19's `Problem` from closed to open needs a KILN19 amendment note. | The generated interface compiles against `go/source-control-git` unchanged. |
| **S2b** | Move about 1,000 lines of logic out of the port: `NewChangeSet`'s validation, sort and merge; `ValidatePath`; the `kiln.change-list/1` parser; the English catalog. Each goes into an implementation, or into a promise plus vectors (`ordered by path`). | Vectors and the CWE suite pass on the git adapter. |
| **S2c** | Replace `simulated/` with generated doubles. A `reference` implementation is kept only if a root wires it. | The build tool's tests use doubles. |
| **S3** | **Cutoff pilot, `vos-sched-contract`.** It is VOS class K and `kind = "contract"`, with 3 implementations, 7 dependents and no features. Digests, views, `verify_set`, the class K profile, the Rust use check, per-package `Cargo.lock`, the required regeneration check; **shadow mode**. **Entry criterion:** the pilot's closure is green in 3 consecutive full builds on every OS. | The shadow criteria below hold. |
| **S4** | Cutoff on for `vos-sched-contract` in pull requests. | A change to `vos-sched-rr` alone verifies only itself, its suites, and the roots that wire it. A deliberate **digest** escape, built from a contract change with a view hole (an implementation change cannot produce one), exercises §8. |
| **S5** | **The lexer, in stages:** (1) a contract that mirrors today's shape; (2) codemods; (3) the front-end move (VER36 §5.6); (4) the `Token`, error-code and view breaks. | Per stage. |
| **S6** | Generated bridges replace the wasm wrappers, by ratchet. | Each bridge passes its vectors and the CWE suite. |

**Shadow criteria.** Mutants are not trials (they belong to the mutation gate); a trial is one pull
request. `vos-sched-contract` had 8 commits from 2026-11-17 to 2026-12-22, so trials accrue slowly,
and S3 also runs a **historical analysis**: for each past pull request touching the pilot, which
dependents' outcomes changed, and would the suite have caught it? The bar is Q5; the recommendation
is 60 trials pooled across the first contracts, plus the catch-up and full builds.

Windows pull-request sharding, with the VOS-core rule amendment, proceeds in parallel.

## 13. Open questions for the owner

| # | Question | Recommendation |
|---|---|---|
| Q1 | **Exemptions.** Does a test-infrastructure role exist at all under O7? May `sha256` hold a dual role (108 of its dependents are dev, 75 normal)? | Yes to both. Test infrastructure is limited to `test-bootstrap` and the doubles runtime; `sha256` in that role is keyed on its full source digest. |
| Q2 | **Retire `required_capabilities.json`?** | See VER36 Q1. |
| Q3 | **CODEOWNERS** for `ci.yml`, the build tool, vector directories and role metadata? | Yes for `ci.yml`, the build tool and roles. Vectors go through VER29's trailer gate. |
| Q4 | **Claim wording.** | **Answered:** "cannot break any test above it" (§0.2). |
| Q5 | **Parameters:** 60 pooled trials; 3 consecutive green full builds; a 50-commit cap; the 14-day / 10-merge / 60-day clock. | Accept; revisit after S3. |
| Q6 | **Deploy gating.** Deploys run on `push` without CI. Gate them, or accept the exposure with redeploy (§8.6)? | Accept for the pilots; gate once cutoff covers a deployed site's closure. |
| Q7 | **When `main` stays red,** carry failing packages forward into the next catch-up range, instead of only advancing the base on success? | Yes: base on the last success, plus the packages that failed since. |
| Q8 | **Mosaic.** Correct decision 3: Mosaic packages are build-time consumers, not bridges (§2.1). | Accept. |
| Q9 | **Bridges.** Approve the artefact edge from a root to an assembly's built output (§2.2 rule 2)? | Accept (the coordinator's call). |

## 14. Review response

**Round 1** (on r1).

| Findings | Where |
|---|---|
| C1 soundness; C2 additions | §5.1, §3.1 (`V`), §4.2; VER36 §3 to §7 |
| H1 reference index; H2 foreign items; H3 build-time execution | §10, §4.4, §4.3 |
| H4 trust root; H5 `verify_set`; H6 laundering; H7 canonicalisation | §7, §6, §8.7, §3.1 |
| H8 KILN08 and KILN10; H9 escapes; H10 shadow statistics | §9, §8, §12 |
| M1 to M6 (enforcement, perturbation, surface, configuration, unknown, deploys) | §2.2, §3.4, §5.2, §3.3, §8.6 |
| LOW | §1.1, §1.2, §10 |

**Round 2** (on r2).

| Findings | Where |
|---|---|
| C-1 no per-merge run on `main` | superseded by O12: §8.2 |
| C-2 #21934 and O2 | §4.2; views D4, §3.1 |
| H-1, H-2, H-3 (outputs, replay, end-to-end) | §5.1; VER36 §4.5, §6, §5.6 |
| H-4, H-5, H-6 (trust root, digests, committed output) | §7, §3.1, §3.2 |
| H-7 computed closure; H-8 pilot; H-9 capabilities; H-10 reads; H-11 laundering | §4.5, §2.2; §12; VER36 §2.2; §2.2 rule 4; §8.7 |
| M-1 to M-10 | §12, Q5; VER36 §6; §8.6, Q6; §3.1; VER36 §10; §6; §3.3; VER36 §4; §2.1, Q1; VER36 §11 |
| L-1 to L-7 | §10; VER36 §5.6, §2.4, §9.1, §2.7, §4.6, §2.5 |

**Round 3** (on r3).

| Finding | Where answered |
|---|---|
| C-1 no green full build; whole-build "green" | §8.3 to §8.5 per package, per OS; §8.1 health facts (#22497); S3 entry criterion; S-green |
| H-1 decisions 6 and 7 missing | O11, O12; §8.2 (last *successful* base, `actions: read`, cost, attribution); VER36 §5.7 (CWE suite, gate, negative controls) |
| H-2 `D` defeats views | §3.1 (`V` redefined; per-operation doubles; field-path streams; pure view bytes); §4.2 |
| H-3 views unenforced | §3.4; VER36 §3.3 |
| H-4 doubles in a featureless crate | D1; §2.1 three packages; §3.2; §3.3 |
| H-5 bridges against rule 2 | §2.2 rule 2 artefact edge; §2.6 capability handle; §4.1 bridge row |
| H-6 directed-graph pilot | D10; §1.2; S3 to S4 on `vos-sched-contract` (owner decision 8) |
| H-7 "fearless" over-claims | §0.2 promise; §1.3 digest and semantic escapes; §8.3; S4 |
| M-1 dispatch | §2.5; VER36 §3.5, §10 |
| M-2 view location | VER36 §3.3, §10 |
| M-3 test infrastructure | §2.1, §2.3, §4.1, Q1 |
| M-4, M-5 epoch and budget | VER36 §4.2, §4.3, §4.7 |
| M-6 consumer-vector deadlock | §8.7; VER36 §8 |
| M-7 bisection and clock | §8.4, §8.5 |
| M-8 Mosaic | §2.1, §2.6, §4.2, Q8 |
| M-9 regeneration check as a precondition | §3.2, §4.1 |
| M-10 roles from base | §3.6, §2.2 rule 6 |
| M-11 SourceControl size | S2a to S2c |
| M-12 46% | §7.2 |
| L-1 reads count, shared directories | §2.2 rule 4 |
| L-3 comment row | §3.1 |
| L-5 `vos-model-sat` → `vos-link` | §2.2 rule 2, §2.3 |
| L-11 base tools decide only cutoff | §7.1 |
| L-2, L-4, L-6 to L-10 | VER36 §14 |
| INFO: `lexer`'s unused `directed-graph` edge | §2.3, S1 |
| Part D owner questions 1 to 6 | Q1, Q4, Q8, Q9; decision 8; §8.3 |

## 15. Change record

- **r1** (`f1c2c53d253`): extracted interfaces; perturbation.
- **r2** (`c71afe327e5`): contract packages and the dependency rule; doubles; base tools.
- **r3** (`123d8c052b2`): views; four digests; committed code; bridges; full-build escapes; pilots
  SourceControl and directed-graph.
- **r4** (this revision): O11 and O12; the promise "cannot break any test above it"; digest and
  semantic escapes; three packages per contract; `V` redefined around what callers observe; enforced
  views; the regeneration check as a precondition; roles read from base; artefact edges for bridges;
  test infrastructure, negative-control fixtures, Mosaic as build-time consumers; generic view
  bounds; the catch-up `main` build; per-package, per-OS green with bisection over all merges; the
  `vos-sched-contract` pilot behind a green-closure entry criterion; SourceControl in three steps;
  the global list scoped (46%).
