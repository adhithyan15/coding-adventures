# KILN21 — Rebuild only what can see the change

| | |
|---|---|
| **Status** | r3, revised after adversarial review rounds 1 and 2 and the owner's decisions of 2026-12-22. Specification only; nothing here is implemented. r1 is `f1c2c53d253`, r2 is `c71afe327e5`. |
| **Owner** | The build-tool / Kiln lane. |
| **Applies to** | The Go build tool's change detection (`code/programs/go/build-tool`), the CI workflows that read its plan, and later a successor to KILN08 (§9.2). |
| **Companion** | [VER36](VER36-warrant-interfaces-and-contract-packages.md) r2: what a contract *is* (Warrant source, generated interfaces, views, doubles, bridges, the test armory). This spec owns what the *build* does with contracts. |
| **Related** | [VOS01](VOS01-component-contract-model.md) and [VOS02](VOS02-interface-contracts-and-profile-linking.md) (contract packages, kinds, profiles), [VER29](VER29-layer-contract-linking.md) (§5.3.1, §11.2), [KILN18](KILN18-hermetic-verified-roadmap.md) §3.4, [KILN19](KILN19-source-control-port.md), [KILN04](KILN04-traced-read-sets.md), KILN08, KILN10, `build-plan-sharding.md`, `ci-gate-registry.md`, CLAUDE.md rules 16 to 19. |

Every rule is marked **today** (it exists; the citation says where) or **planned**. A planned check
is never reported as a pass. Counts are from `origin/main` at `3190d8bd462` unless a section says
otherwise.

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

The owner's answers to the round-2 questions, the same day: per-caller views, **adopt**; the safety
net on `main`, **rely on the daily full build**; generated code, **commit it with a regeneration
check**; pilots, **SourceControl and directed-graph**.

### 0.2 The success criterion

**A package can be changed fearlessly** (O10): any edit that keeps its contract green cannot break
anything above it, and CI verifies only what can see the edit. Success is measured as coupling, not
as package count (§1.3). Package count is not a cost this spec tries to reduce.

### 0.3 Decisions

| # | Decision | Section |
|---|---|---|
| D1 | Every reusable package is a **contract package** plus one or more **implementation packages**, with no size threshold (O3, O7). The contract is written once, in Warrant (VER36). | 2 |
| D2 | **The dependency rule.** Only composition roots (applications, assemblies, test assemblies) depend on implementations, plus an implementation's own tests. Nothing depends on a composition root. No package reads another's files except a contract's published data. | 2.2 |
| D3 | Callers' tests get generated doubles that vary every open dimension (O5, O6). This makes reliance on open behaviour **visible in the caller's own pull request**; it does not make Hyrum's law impossible. | 5 |
| D4 | **Per-caller views** (owner answer): each caller declares the subset of a contract it uses, with its own digest. A change that leaves a view's digest unchanged verifies nobody behind that view, so pure additions verify no caller. This is how O2 is met. | 3, 4 |
| D5 | Digests are split: interface `I`, doubles `D`, suite `S`, and per-view `V`. | 3 |
| D6 | Generated code (interfaces, views, doubles, bridges) is **committed**, with regeneration-check jobs (owner answer). BUILD files stay generated at build time (the Kiln goal). | 3.2 |
| D7 | Swapping an implementation is a one-line change at the root; a cross-language implementation is a generated **bridge** that passes the same vectors (O9). | 2.6 |
| D8 | Escapes are found by the existing full builds, with up to about a day's lag; there is no per-merge safety-net run (owner answer). | 8 |
| D9 | Digests and cutoff decisions are computed by the **base revision's** tools over committed bytes. This defends against accidents, not against a malicious pull request (§7.4). | 7 |
| D10 | Pilots: VER04z G6 **SourceControl** for the language, generator and doubles; **directed-graph** for cutoff. The lexer follows in four stages. | 12 |
| D11 | r1's extracted-surface fallback is **not planned** (§10). | 10 |

## 1. Why

### 1.1 The case that prompted this

Pull request #21934 (open, unmerged) touched four packages: the crates `rust/lexer`, `rust/parser`
and `rust/grammar-tools`, and the program `code/programs/rust/grammar-tools` (its file list, read
2026-12-22).

- **The change.** A rewrite inside `grammar_lexer.rs` (+1,210 −373) plus **new public items** in all
  three crates: snapshot, restore and `next_token_in_mode` in `lexer`; `pub mod token_source`,
  `ResumableLexer` and `RelexStats` in `parser`; `pub mod relex` and
  `parse_parser_grammar_with_relex` in `grammar-tools`. It also changes an existing operation:
  `parse_parser_grammar` now refuses a source with a relex section.
- **What detect computed.** "4 packages changed, 985 affected".
- **What Windows did.** The unsharded Windows leg built 879 packages in one job (801 Rust crates, 45
  wasm, 29 Mosaic, 4 others) and hit GitHub's 6-hour limit after 5 h 22 min, on two runs. The
  VOS-core rule of `ci-gate-registry.md` §"VOS core Rust packages get native Windows runtime
  coverage on incremental PRs" forces one unsharded Windows row; the owner has decided to amend it,
  in the parallel Windows-sharding work.

### 1.2 Coupling today

| Package | Direct dependents, build graph | Transitive closure (review, includes itself, dev edges transitive) | Build tool's real selection (review) | Direct Cargo dependents, all kinds |
|---|---:|---:|---:|---:|
| `rust/lexer` | 344 | 827 | 569 | 179 (175 normal, 4 dev) |
| `rust/parser` | 309 | 771 | 513 | 146 (143, 3) |
| `rust/grammar-tools` | 311 | 829 | 607 | 123 (121, 2) plus 5 build |
| `rust/directed-graph` | — | — | — | 18 |

The build-graph column includes non-Rust wrappers; the Cargo column is computed from every
`Cargo.toml` under `code/packages/rust` and `code/programs/rust`. Of `lexer`'s 179, 49 are
`*-lexer` and 43 are `*-parser` crates. `lexer` has 186 `#[test]` functions of its own.

### 1.3 How coupling is measured (planned)

The build tool records these per merge, from the plans it emits, and a ratchet (KILN18 §3.4) keeps
each from rising:

| Metric | Definition | Target |
|---|---|---|
| **Blast radius** of an internal change to `P` | the size of `verify_set` when only `P`'s implementation changes | `P`, its contract suite, and the composition roots that wire `P` |
| **Verification depth** | the longest dependency path from a changed package to a member of `verify_set` | 1 for an implementation change; 1 per changed view for a contract change |
| **Edges onto implementations** | direct edges, test edges included, from a package that is not a composition root onto an implementation or unclassified package with dependents (§2.3) | 0 |
| **Escapes per merge** | full-build failures attributed to a cut edge (§8), per merge that used cutoff | 0; any escape revokes (§8.3) |

### 1.4 Why the rebuild is a symptom

Rebuilding every dependent is the only safe policy while a dependent may rely on anything a package
does: error text, the order of a returned list, a field reached by reflection, a file under `src/`.
That is Hyrum's law. So cutoff (stop at a boundary whose interface did not change) is unsound
without the second half: callers can reach only the contract, and what the contract leaves open
reaches them varied.

## 2. Packages and edges

### 2.1 Roles (planned)

The vocabulary is VOS02's (§0, §3), widened to the whole repository. A package's role is recorded
in package metadata, reusing VOS02's `vos.toml` schema (`kind`, `contract`) rather than a new field
(VER36 §9.2).

| Role | What it is | May depend on (every target, test and build edges included) |
|---|---|---|
| **Contract** | Committed Warrant-generated interface, doubles, shim, armory and vectors for one language (VER36 §2); callers' views are generated into the callers (VER36 §3.3). No implementation. | Contracts; test infrastructure (test targets only) |
| **Implementation** | Realises a contract. VOS02 kind `production`, `reference` or `any`. | Contracts; test infrastructure (test targets only) |
| **Bridge** | A generated implementation of a contract in one language backed by an implementation in another (§2.6). | Contracts; the foreign artefact it wraps, supplied by a root |
| **Application** | `code/programs/**`; ships. | Anything except another composition root |
| **Assembly** | Wires implementations for shipping: a VOS02 profile, a wasm or native module that links an implementation. | Anything except another composition root |
| **Test assembly** | A composition root with no dependents whose only purpose is integration tests: "this Python text parses to this AST" with the real lexer, parser and grammar. | Anything except another composition root |
| **Test infrastructure** | Depended on only by test targets: `test-bootstrap` (121 direct Cargo dependents today) and the doubles runtime (VER36 §4). | Contracts and test infrastructure |

There is no other exemption (O7). A pure function such as `sha256` (183 direct Cargo dependents)
gets a contract too; VER36 §3.5 says how that stays cheap, and Q1 keeps the cost open.

### 2.2 The dependency rule (planned)

1. Only an application, an assembly or a test assembly may depend on an implementation or a bridge.
   An implementation's own test target may depend on itself, only to run its contract suite and
   its unit tests.
2. **Nothing depends on a composition root.** This closes "declare my library an assembly". Today
   no package depends on any `code/packages/wasm/*` package (review, round 2).
3. A `reference` implementation is an implementation (VOS02 §3.1 calls it "an executable oracle for
   monitors and tests"; under this rule that use is confined to roots and test assemblies).
4. **No cross-package reads.** No package reads a file under another package's directory, in any
   lane, by any route (`include*!`, `#[path]`, `build.rs`, relative file I/O, Python `importlib`,
   TypeScript relative deep imports), except a contract package's declared published data. This
   generalises VOS01 SH15 (which bans `include!`, `#[path]` and `build.rs` in VOS components)
   repository-wide. Today there are 351 `include*!("../../…")` sites in 141 Rust files, for example
   `aarch64-gatelevel/tests/python_differential.rs` including a file of `aarch64-simulator`.
5. **Role changes** to any composition-root role need code-owner review (§13 Q3) and are counted by
   the ratchet.

### 2.3 The ratchet (planned)

A committed baseline of **sites**, in KILN18 §3.4's shape (a site is the edge `from → to`, its kind
and target; a moved site counts as new), holds every edge that rule 1, 2 or 4 forbids. It may only
fall. Today `rust/lexer` alone has 179 such Cargo edges; the cross-package reads above are sites too.

### 2.4 What callers' tests get

Callers' unit tests use doubles generated from the contract: a scriptable stub (with `assume` and
`expect_real` scripts), a recording spy, a mock and a hostile double (VER36 §4). The real
implementation is exercised by its contract suite and by roots and test assemblies, which wrap it
in a generated conformance shim (VER36 §4.4).

### 2.5 Rust: generic callers, monomorphised once

A Rust caller takes a type parameter bounded by its generated **view trait** (VER36 §3.3), or one
associated type of a profile trait, as VOS02 §5.1's spine does (`<P::Ready as
ReadySet>::insert`). The implementation is instantiated only at a root: no dynamic dispatch in hot
paths, and no implementation code in a caller's crate. Borrowed shapes are allowed (VER36 §2.3).
Costs: monomorphisation moves to roots, which build slower; type-parameter lists grow with stack
depth, mitigated by one profile trait with associated types.

### 2.6 Swapping, and cross-language bridges (planned)

Swapping an implementation is one line at a root: the `impl Profile` type, the constructor a Go
`main` calls, the factory a TypeScript entry point passes. A cross-language implementation is a
**bridge**, generated from the same contract (VER36 §3.6): for example the TypeScript interface
backed by the Rust implementation compiled to wasm, or the reverse. A bridge passes the same
contract vectors as a native implementation. It may copy a borrowed shape at the boundary, and the
copy is declared in the bridge's generated metadata. Today's 45 wasm and 29 Mosaic wrappers that
#21934 rebuilt are hand-written bridges; they become generated bridges under the ratchet.

## 3. Digests

### 3.1 Four digests per contract (planned)

Each is SHA-256 over a tag and the listed bytes, computed by base tools (§7) from **committed**
files.

| Digest | Covers | A change re-verifies |
|---|---|---|
| `I(K)` interface | the canonical lane-neutral Warrant source (types, ops, promises, claims, capability parameters); every committed generated interface; item digests of every foreign item reachable from `K`'s surface (§4.4) | every implementation and bridge of `K`; every root and test assembly whose closure contains `K` (generic code fails only there); callers whose `V` changed |
| `D(K)` doubles | committed generated doubles, the conformance shim, the variation schedules | the tests (not the compile) of every caller of `K` |
| `S(K)` suite | vector files; the generated armory; registered consumer vectors (VER36 §6); every file the suite reads (traced, §3.4) | every implementation and bridge of `K`, their suites, and the roots and test assemblies that wire them |
| `V(C, K)` view | the items of `K` that caller `C`'s `uses` view names, their transitive type closure, and every promise and claim that mentions only those items (VER36 §3.3) | `C` (compile and tests); then propagation continues only if `C`'s own `I` changed |

Canonicalisation is token-level and applies to Warrant source only: comments and layout are
removed; literals and directives are kept. Vectors, data and generated code are hashed byte-exact.

### 3.2 Committed generated code (owner answer)

Generated interfaces, views, doubles and bridges are committed, as the 102 committed `*_grammar.rs`
files are today, and a regeneration-check job fails when committed bytes differ from the head
generator's output, as the `rust-`, `ruby-`, `mosaic-` and `swift-grammar-regen-check` jobs do
today (`ci-gates.json`). Consequences: base tools hash head bytes without running any head
generator (§7.1); editors, type checkers and publishing see real files (CLAUDE.md rule 10); and
there is no per-OS generation drift.

### 3.3 One digest per contract, unknown otherwise

Contract packages contain no `cfg` and no Cargo features (planned rule), so each digest has one
value for every OS and configuration. A digest is **unknown** when any input cannot be computed: no
generated interface for a lane the package publishes, an untraced or undeclared read, a missing or
unreadable base digest, or a contract or view **newly added at head**. Unknown is never
"unchanged": it verifies the full uncut closure.

### 3.4 Traced reads (planned)

A contract suite **and every caller** is eligible for cutoff only once its reads are traced
(KILN04; KILN18 §4.1 level H1) and equal its declared inputs. Today `repository_inputs.go` is
hand-written and 208 Rust files mention `grammars`.

## 4. What a change verifies

### 4.1 The table (planned)

| What changed | `verify_set` |
|---|---|
| An implementation `P` only | `P`, its contract suite (with consumer vectors), and every root and test assembly that wires `P` — **if** the ratchet lists no forbidden edge onto `P`. Otherwise `P`'s full reverse closure (§4.5). |
| Contract `K`, nothing but comments | `K`'s own checks (regeneration, vectors against every double, VER36 §4.5) |
| `I(K)` | §3.1 row `I`: implementations, bridges, roots and test assemblies containing `K`, callers whose view changed |
| `D(K)` | §3.1 row `D` |
| `S(K)` | §3.1 row `S` |
| A registered consumer vector of `C` targeting `K` | the implementations of `K` and their suites |
| A build-time edge (`[build-dependencies]`, proc-macro, generator in `build.rs`, a file `include!`d from another package) | keyed on the full source digest of the build-time package; cutoff never applies (§4.3) |
| A global input (§7.2) | cutoff disabled for the run |
| Anything unknown, or a package with no role | its uncut closure, as today |
| Files the pull request edits | always in the set |

### 4.2 #21934, stated honestly

Under r2's rule (any `I(K)` change verifies every direct caller), #21934 would have verified every
direct caller of all three contracts: 179, 146 and 123 Cargo dependents before wrappers, then cut
off at their own contracts. That was a deviation from O2, now removed by views. Under r3:

- **The new items** (snapshot, restore, `ResumableLexer`, `relex`, …) appear in no existing view, so
  they verify no caller. `parser` and the `grammar-tools` program, which consume them in the same
  pull request, are verified because the pull request edits them (O2's "people updating or
  consuming the new API").
- **The rewrite inside `grammar_lexer.rs`** is an implementation change: the implementation, its
  suite and its roots and test assemblies.
- **`parse_parser_grammar`'s new refusal** is a behaviour change of an existing operation. If the
  contract records it (a `rejects` clause or a vector), every caller whose view uses that operation
  is verified, which O2 asks for. If it does not, only the implementation's suite and the roots see
  it, which is the case §5 and §8 exist for.

None of this applies until the lexer is behind a contract, which is stage 4 of §12.

### 4.3 Build-time execution

Where `P` runs while `C` is built, `C`'s build depends on everything `P` does, so the edge is keyed
on `P`'s full source digest. Five Rust crates have `grammar-tools` as a `[build-dependency]` today.
r2's "output cutoff" for generators is **deleted** until shadow evidence exists (round 2, H-4): a
generator change is a global input (§7.2). With committed generated output, a generator change that
alters output also changes committed bytes, which change the digests through the normal path.

### 4.4 Re-exports and foreign items

A contract that names another contract's type refers to it and never re-publishes it (VER04n OF2).
`I(K)` includes the item digest of every foreign item reachable from `K`'s surface, transitively,
and a view's `V` includes those its items reach. Today `mccarthy-lisp-lexer` and `twig-lexer`
re-export `lexer::token::LexerError`; in the contract world that becomes a reference.

### 4.5 "Nothing else can depend on `P`" is computed, not assumed

`verify_set` for an implementation is its **actual** reverse closure in the declared graph,
restricted to roots and test assemblies only when the ratchet's site list holds no forbidden edge
onto `P` and no cross-package read of `P`'s files. While any grandfathered edge exists, `P` gets no
cutoff.

## 5. What cutoff claims

### 5.1 Soundness, stated honestly

> Skipping a caller is sound **to the extent that the contract subsumes what the caller's tests
> observe across the boundary**.

Callers' tests observe only doubles, so the question is whether the real implementation does what
the doubles do. VER36 carries four mechanisms:

1. contract vectors run against the real implementation **and** against every double and bridge;
2. `expect_real` stub scripts and recorded root runs replay against head `P` (VER36 §6); `assume`
   scripts are hypothetical and are not replayed;
3. an **output-space coverage check**: outputs recorded at roots and in the suite, classified by
   shape (length, error code, empty, singleton, boundary), must be producible by the hostile
   double's generator; a class it cannot produce blocks cutoff eligibility (VER36 §4.5);
4. a mutation gate (VER36 §7).

Expectations are literal data, never computed by calling `P`.

### 5.2 Open behaviour is varied

r1's perturbation mode is removed. The contract decides every observable dimension; generated
doubles vary each open one per call from an injected seed (deterministic adversarial schedules
first, then seeds from a weekly epoch); roots' conformance shims re-scramble the real
implementation's open dimensions (VER36 §2.5, §4). A seed-dependent failure is a reliance bug, never
retried or quarantined (VER36 §4.7).

### 5.3 The claim is visibility, not impossibility

O1 and O6 ask for Hyrum's law to be impossible. This spec claims that **reliance on a
declared-open dimension fails in the caller's own pull request**. Reliance no test observes,
performance, undeclared panics, dimensions outside the type system, legal outputs no double
produced, and side channels remain; VER36 §4.6 maps each to its layer or records it as a gap.
§13 Q4 asks the owner to accept this wording.

## 6. `verify_set` and the uncut sets

The plan gains `verify_set` **per OS**, beside each OS's `affected_packages` (the plan already
carries per-OS `platform_overrides`, **today**). `affected_packages` keeps its meaning (the uncut
closure). Only the PR build jobs read `verify_set`. These keep the uncut closure:

- every `cigates` decision (`internal/cigates/cigates.go`, `code/specs/data/ci-gates.json`): Miri,
  the Windows acceptance rows including the VOS-core row, Mosaic native acceptance,
  `safex-rust-qualification` and the rest;
- repository-input consumers, fixture seeds, dev-dependent triggers and prerequisite expansion;
- pushes to `main`, schedules and `workflow_dispatch`.

So the Windows saving for a lexer change depends on the amended VOS-core rule (§1.1), not on cutoff
alone. I did not measure how much of the 879-package Windows leg gates add beyond the affected set;
S3's shadow mode records it.

Cutoff is disabled by `-force`, the `ci-full-build` label (**today**, `build-plan-sharding.md`) and a
new `ci-no-cutoff` label (**planned**). The plan records, per skipped package, the reason and the
digests compared.

## 7. The trust root

### 7.1 Base tools over committed bytes

**Today** CI builds the build tool from the pull request's own checkout (`ci.yml`, detect job, `go
build -o ../../../../build-tool .`). **Planned:** the detect job builds the build tool and
canonicaliser from the **base** revision and hashes the head's **committed** generated bytes; no
head generator runs in detect. A separate regeneration-check job runs the head generator and fails
on any difference.

### 7.2 Global inputs disable cutoff

`mise.toml`; `code/specs/data/toolchain-pins.json` and every toolchain pin (`toolchain: "1.100.0"` in
`ci.yml`); `.cargo/`, `code/.cargo/` and `code/packages/rust/.cargo/`; the workspace
`code/packages/rust/Cargo.toml`; `.github/**`; `code/specs/data/ci-gates.json` and the shared paths
its gates list; `code/scripts/**` that CI runs; the build tool, canonicaliser, Warrant generator,
doubles runtime and bridge generator; the revocation list. A package's own `BUILD` or `BUILD_<os>`
disables cutoff for that package's closure.

`code/packages/rust/Cargo.lock` is global today. Since 2026-11-22, 122 of 361 commits on main that
touched Rust packages (34%) touched `Cargo.lock`, and 149 (41%) touched it, the workspace
`Cargo.toml`, `.cargo/config.toml`, `ci.yml` or the build tool. **Planned refinement:** diff the
resolved versions per package and treat only packages whose resolved closure changed as changed.

### 7.3 Missing evidence

A missing base digest or a newly added contract or view is unknown (§3.3). An unreadable or
malformed revocation list counts as **every contract revoked**.

### 7.4 What this does not defend against

`pull_request` runs use the pull request's own `ci.yml`, and `ci.yml` is not in
`.github/CODEOWNERS` today. So base tools defend against accidents and naive gaming, **not** against
a malicious pull request, which can edit the workflow that runs them. The real control is
code-owner review of `ci.yml`, the build tool, vector directories and role changes (§13 Q3).

## 8. Escapes, with a day's lag

### 8.1 What exists today

- Ordinary pushes to `main` run the incremental affected build on **Linux only** (`ci.yml`: the
  matrix for a push is `entries = [LINUX]`). `needs_macos` says "main's only cross-OS coverage is
  the daily full build … there is no per-merge safety net."
- `main` runs share one concurrency group that keeps only the newest waiting run. Of the last 100
  `push` runs of `ci.yml` on `main` (read 2026-12-22), **87 were cancelled**, 10 succeeded, 1 failed
  and 2 were in progress.
- Full builds: Linux, 15 shards, every 6 hours; macOS and Windows, 15 shards each, once a day at
  00:00 UTC (`build-plan-sharding.md`, "Cross-OS daily full build").

The owner chose to **rely on these full builds**. There is no per-merge skipped-set run.

### 8.2 Detection and attribution

An **escape** is a package that fails in a full build and that a cutoff decision skipped in a pull
request merged since that OS's last green full build.

1. The build tool lists the merged pull requests since the last green full build on that OS whose
   recorded plans skipped the failing package (the **candidate cut edges**).
2. It bisects over those merges only, building the failing package at each candidate, and names
   the first merge at which it fails.
3. It files an issue labelled `cutoff-escape` naming `P`, the caller and the behaviour.
4. Linux escapes surface within about 6 hours; macOS and Windows within about a day.

A failure that reproduces only under a fresh variation seed is a `reliance-bug` (VER36 §4.7), not an
escape.

### 8.3 Revocation and closure

- **On detection**, every contract on a candidate cut edge is added to the revocation list
  (`code/specs/data/cutoff-revocations.json`, planned, committed) until bisection names one; then
  only that contract stays revoked.
- **Closed** only by adding a vector that pins the behaviour, or by reverting the change, **and** a
  green full build on every OS. Never by disabling a test or exempting a caller. A lesson is
  recorded with `lessons.py`.
- **Re-enabled** after 10 merges that change any implementation of the contract, **and** at least
  14 days, **and** a green daily full build after the last of them.

### 8.4 The exposure, stated plainly

- `main` may be red for up to about a day after an escaping merge (6 hours on Linux).
- The 24 `deploy-*.yml` workflows trigger on `push` with path filters; none waits for CI
  (`workflow_run` appears in none). A dependent broken by an escape can be **deployed** during the
  lag. Cutoff applies to `pull_request` events only, so the deploy builds the dependent from the
  current revision; its tests were the thing skipped.
- The escape procedure therefore adds a step: redeploy each affected site from the last revision
  with a green full build. Gating deploys on CI is §13 Q6.
- `publish.yml` runs the package's own BUILD; that is credited to that package only.

### 8.5 Contract laundering

Attack: pull request 1 deletes a vector (callers are verified and pass); pull request 2 changes
behaviour under an unchanged digest. VER36 §8 has the rules: any edit or deletion of an existing
vector is a weakening; VER29 §5.3.1's `Contract-Change-Accepted` trailer and
`contract_regression_gate` accept it; a pull request touching a consumer's recorded vectors may not
also touch the implementation or contract they target; and the 14-day revocation window above
counts merges that touch the implementation, which is where step 2 happens.

## 9. Where this lives

### 9.1 The build tool

`build-plan v2` gains, per package: role, the four digests (base and head), the cutoff decision and
its reason; per OS, `verify_set`; per merge, the coupling metrics of §1.3.

### 9.2 Kiln

KILN08 "authorizes no execution skip, output restore, consumer cutoff, interface compatibility
claim", and KILN10 leaves "dependency cutoff" to separate work. A **successor spec to KILN08** (not
yet written) is needed: only a verification **verdict** may be keyed on `I`, `D`, `S` or `V`;
output bytes are always keyed on full source digests; a full build never accepts an
interface-keyed hit. KILN07, KILN08, KILN09 and KILN12 are not edited.

## 10. The extracted-surface fallback: not planned

r1 derived interfaces by extracting each language's surface and indexing references. It is **not
planned**: every reusable package gets a contract (O7), and a package without one keeps today's full
closure. If the owner revives it, it needs what round 1 found: type-checked HIR/THIR over every
target and `cfg`, not rustdoc JSON (no bodies) or `syn` (no types); item digests including layout,
`const fn` bodies, generic and inline helpers, auto traits and attributes; an unknown index for any
Python dynamic access; and enforcement that does not exist today (no `#[doc(hidden)]` lint, no
TypeScript deep-import check, 128 of 526 TypeScript `package.json` files with `"exports"`, no Python
import linter).

## 11. Known gaps

- Performance, memory and complexity are not contract unless declared (VER36 §4.6).
- `unsafe`, reflection and transmutes can read past any generated surface; the planned check is the
  capability analyzer's reach pass (VER29 §8).
- Cutoff reasons about the declared graph; `-validate-build-files` (**today**) keeps declared and
  inferred dependencies equal, and rule 4 of §2.2 adds cross-package reads.
- O8: real implementations will be used widely, so the roots and test assemblies wiring a popular
  implementation will be many. Blast radius then grows with them; that is honest coupling, and the
  metric (§1.3) shows it.
- The base-tool defence is weak against a malicious pull request (§7.4).

## 12. Rollout

| Slice | What | Done when |
|---|---|---|
| **S0** | KILN21 r3 and VER36 r2 approved. | Approved. |
| **S1** | Roles in metadata; the dependency-rule and cross-package-read checks in report-only mode; the ratchet baseline. | Baseline committed; each forbidden edge kind fails with a negative control. |
| **S2** | **Language pilot: VER04z G6 SourceControl.** The port already exists as `go/source-control` and the adapter as `go/source-control-git`; the build tool is its one root. Warrant contract, Go interface, doubles, vectors (VER36 slices). | The generated interface replaces the hand-written port; vectors pass on the git adapter and on every double. |
| **S3** | **Cutoff pilot: directed-graph** (18 direct Cargo dependents; it depends on `graph`, which gets a contract first). Digests, views and `verify_set` in the plan; **shadow mode**. | The shadow criteria below hold. |
| **S4** | Cutoff on for the directed-graph contracts in pull requests. | An implementation-only change verifies only the implementation, its suite and its roots; a deliberate escape exercises §8. |
| **S5** | **The lexer, in stages:** (1) a contract mirroring today's shape (owned `Text`, `TokenType`, `type_name`); (2) batched codemods from field access to accessors; (3) the front-end move (VER36 §5.6); (4) only then the `Token`, error-code and view breaks. | Per stage. |
| **S6** | Generated bridges replace the wasm and Mosaic wrappers, by ratchet. | Each bridge passes its contract's vectors. |

**Shadow criteria (round 2, M-1).** Mutants do not count: they are the mutation gate. A trial is
one pull request; trials within a pull request are correlated. Replaying old pull requests against
a contract that did not exist is not possible, so S3 runs a **historical analysis** instead: for
each past pull request touching the pilot, which dependents' test outcomes changed, and would the
contract suite have caught it. The real-trial bar is the owner's choice (§13 Q5); the recommendation
is 60 PR-level trials pooled across the first contracts (about a 5% bound on the escape rate) plus
the full builds, accepting their lag of up to a day.

**In parallel:** Windows pull-request sharding, in another pull request, including the VOS-core rule
amendment. It is not replaced by this spec.

## 13. Open questions for the owner

| # | Question | Recommendation |
|---|---|---|
| Q1 | Exemptions. The only role outside the rule is **test infrastructure**. Is a contract for every pure function (183 `sha256` callers taking a parameter in Rust) acceptable? | Yes, with VER36 §3.5's monomorphic contracts; revisit with S3's measured cost. |
| Q2 | Retire `required_capabilities.json`? This reverses VER04z §1 (2026-12-17), amends CLAUDE.md rules 17 and 19, and deletes about 3,700 explicit empty manifests against Spec 13's hardening rationale. | VER36 Q1. |
| Q3 | CODEOWNERS review for `.github/workflows/ci.yml`, `code/programs/go/build-tool/`, every `vectors/` and consumer-vector directory, and role metadata? With one owner, this makes every such change wait for the owner. | Yes for `ci.yml`, the build tool and role changes; vector directories through VER29's trailer gate instead. |
| Q4 | The claim: "reliance on open behaviour is made visible", not "Hyrum's law is impossible". | Accept. |
| Q5 | Shadow bar: 60 pooled PR-level trials plus the full builds, or wait for more? | 60 plus the full builds. |
| Q6 | Deploys run on push without waiting for CI. Gate them on a green full build, or accept the exposure with the rollback step (§8.4)? | Accept with rollback for the pilots; revisit when cutoff covers a deployed site's closure. |

## 14. Review response

**Round 1** (findings C1 to M6 and LOW, on r1).

| Finding | Where answered |
|---|---|
| C1 soundness | §5.1; VER36 §4.5, §6, §7 |
| C2 additions | §3.1 (`V`), §4.2; VER36 §3.2 to §3.4 |
| H1 reference index | §10 (not planned) |
| H2 foreign items | §4.4 |
| H3 build-time execution | §4.3 |
| H4 trust root | §7 |
| H5 `verify_set` | §6 |
| H6 laundering | §8.5; VER36 §8 |
| H7 canonicalisation | §3.1 |
| H8 KILN08, KILN10 | §9.2 |
| H9 escapes | §8 |
| H10 shadow statistics | §12 |
| M1 enforcement | §2.2, §3.4, §10 |
| M2 perturbation | §5.2; VER36 §4 |
| M3 surface gaps | §10; VER36 §3.4 |
| M4 per-configuration digest | §3.3 (no `cfg` in contracts) |
| M5 unknown | §3.3 |
| M6 deploys | §8.4 |
| LOW (counts, "4 packages", rustdoc) | §1.1, §1.2, §10 |

**Round 2** (findings on r2).

| Finding | Where answered |
|---|---|
| C-1 no per-merge run on `main` | §8.1 corrects the facts; the owner chose the full builds (D8); §8.2 to §8.4 |
| C-2 #21934 and O2 | §4.2; views D4, §3.1 |
| H-1 legal outputs no double produces | §5.1 item 3; VER36 §4.5, §4.6 |
| H-2 stub replay | §5.1 item 2; VER36 §4.1, §6 |
| H-3 end-to-end tests | §2.1 test assemblies; VER36 §5.6 |
| H-4 trust root | §4.3, §7 |
| H-5 digest coverage | §3.1 |
| H-6 committed output | §3.2 (owner answer) |
| H-7 computed reverse closure; nothing depends on a root | §4.5, §2.2 rules 2 and 5 |
| H-8 pilot and order | §12 |
| H-9 capability example | VER36 §2.2 |
| H-10 cross-package reads | §2.2 rule 4, §3.4 |
| H-11 laundering enforceability | §8.3, §8.5; VER36 §8 |
| M-1 shadow criteria | §12, Q5 |
| M-2 consumer vectors' location | §3.1 (`S`), §4.1; VER36 §6 |
| M-3 deploys | §8.4, Q6 |
| M-4 roots on contract change | §3.1 row `I` |
| M-5 other specs | VER36 §10 |
| M-6 per-OS `verify_set`; VOS-core row | §6, §1.1 |
| M-7 per-configuration digests | §3.3 |
| M-8 seeds | §5.2; VER36 §4.2, §4.3, §4.7 |
| M-9 roles | §2.1, Q1 |
| M-10 slice sizes | VER36 §11 |
| L-1 dead fallback | §10 |
| L-2 `_grammar.rs` count | VER36 §5.6 |
| L-3 message-assertion citation | VER36 §2.4 |
| L-4 to L-7 | VER36 §9.1, §2.7, §4.6, §2.5 |

## 15. Change record

- **r1** (`f1c2c53d253`): extracted interfaces; perturbation mode; "additions verify nobody".
- **r2** (`c71afe327e5`): contract packages in Warrant and the dependency rule; doubles replace
  perturbation; additions verify direct callers; `verify_set`; base tools; escapes on an assumed
  per-merge `main` run.
- **r3** (this revision): per-caller views meet O2; four digests; committed generated code; bridges
  and one-line swaps; test assemblies and test infrastructure; nothing depends on a root; no
  cross-package reads; escapes via the existing full builds with bisection and a stated day of
  exposure; generator output cutoff deleted; SourceControl and directed-graph pilots, the lexer in
  four stages; the fallback is not planned; facts about `main` corrected.
