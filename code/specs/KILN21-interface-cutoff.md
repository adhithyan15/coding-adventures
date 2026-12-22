# KILN21 — Rebuild only what can see the change

| | |
|---|---|
| **Status** | r2, revised after adversarial review round 1 and the owner's direction of 2026-12-22. Specification only; nothing here is implemented. r1 is commit `f1c2c53d253`. |
| **Owner** | The build-tool / Kiln lane. |
| **Applies to** | The Go build tool's change detection (`code/programs/go/build-tool`), the CI workflows that consume its plan, and later a successor to KILN08 (§9.2). |
| **Companion** | [VER36](VER36-warrant-interfaces-and-contract-packages.md): the Warrant contract language, the generated interfaces and doubles, and the retirement of `required_capabilities.json`. This spec owns what the *build* does with contracts; VER36 owns what a contract *is*. |
| **Related** | [VOS02](VOS02-interface-contracts-and-profile-linking.md) (contract packages, implementation kinds, profiles), [KILN18](KILN18-hermetic-verified-roadmap.md) §3.4 and §3.5.1, [KILN19](KILN19-source-control-port.md), [KILN04](KILN04-traced-read-sets.md), KILN08, KILN10, `build-plan-sharding.md`, CLAUDE.md rules 16 to 19. |

Every rule below is marked **today** (it exists; the citation says where) or **planned** (it does
not exist yet). A planned check is never reported as a pass.

## 0. Decisions

The owner's words, 2026-12-22, recorded verbatim.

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

| # | Decision | Section |
|---|---|---|
| D1 | O3's two options are combined. An interface is written once, in Warrant, in its own **contract package**; per-language interfaces are generated from it (VER36 §3). | 2 |
| D2 | **The dependency rule.** Only applications and composition roots may depend on an implementation package, plus the implementation's own tests. Every other edge, test edges included, points at a contract package. | 2.2 |
| D3 | Callers' tests get **generated doubles**, never the real implementation and never a `reference` implementation (O5). | 2.3 |
| D4 | The doubles vary every behaviour the contract leaves open, so reliance on it fails in the caller's own pull request (O6). This replaces r1's perturbation mode. It makes reliance *visible*; it does not make it *impossible* (§5.3). | 5.2 |
| D5 | The interface digest is the canonical Warrant contract plus its generated output, byte-exact. An implementation change cannot reach callers; a contract change verifies the contract's direct callers; a generator change verifies nothing downstream if its output is byte-identical. | 3, 4 |
| D6 | r1's extractor and reference index survive **only as a migration fallback** for packages not yet behind a contract (§10). | 10 |
| D7 | Cutoff produces a separate `verify_set`. Everything that today reads the affected set keeps reading the uncut closure (§6). | 6 |
| D8 | Digests and cutoff decisions are computed by the **base revision's** tools (§7). | 7 |

## 1. Why

A change to a package deep in the graph makes CI rebuild and retest everything that depends on it,
whether or not any of those packages could observe the change.

### 1.1 The case that prompted this

Pull request #21934 (open, unmerged) touched four packages: the three crates `rust/lexer`,
`rust/parser` and `rust/grammar-tools`, and the program `code/programs/rust/grammar-tools` (read
from the pull request's file list on 2026-12-22).

- **The change.** Internal work plus new functions for incremental re-lexing (snapshot, restore,
  `next_token_in_mode`). No existing caller uses the new functions.
- **What detect computed.** "4 packages changed, 985 affected".
- **What Windows did.** The unsharded Windows leg built 879 of those packages in one job: 801 Rust
  crates, 45 wasm packages, 29 Mosaic packages and 4 others. It reached GitHub's 6-hour limit after
  5 h 22 min of building and was cancelled at about 99%, on two runs.

### 1.2 The cost in the dependency graph

About 6,450 packages exist (6,448 in `-emit-kiln-graph` on 2026-12-22; 6,467 in #21934's detect job).

| Package | Direct dependents, build graph | Transitive closure (r1, recomputed by the review) | Closure the build tool really selects (review) | Direct Cargo dependents (`[dependencies]` + `[dev-dependencies]`, this revision) |
|---|---:|---:|---:|---:|
| `rust/lexer` | 344 | 827 | 569 | 179 (175 + 4) |
| `rust/parser` | 309 | 771 | 513 | 146 (143 + 3) |
| `rust/grammar-tools` | 311 | 829 | 607 | 123 (121 + 2), plus 5 `[build-dependencies]` |
| `rust/json-lexer` | — | 515 | — | — |

How to read it. The closure column **includes the package itself** and follows dev edges
transitively; the build tool applies a dev edge only once, so its real selections are smaller. The
build-graph direct count includes non-Rust wrappers (wasm, Mosaic); the Cargo column counts Rust
manifests only, computed from every `Cargo.toml` under `code/packages/rust` and
`code/programs/rust` at `1310aee3da8`. Of `rust/lexer`'s 179 direct Cargo dependents, 49 are
`*-lexer` and 43 are `*-parser` crates. `rust/lexer` has 186 tests of its own (`#[test]` count); the
review counted 13,146 in its 175 direct dependents.

### 1.3 Why the rebuild is a symptom

Rebuilding every dependent is the only safe policy while a dependent may rely on anything a package
does: error text, the order of a returned map, a field reached by reflection, a file under `src/`.
That is Hyrum's law. This spec therefore does two things, and the first is unsound without the second:

1. **Cutoff.** Stop propagating a change at a boundary whose interface did not change.
2. **Nothing outside the interface is reachable, and what the interface leaves open is visibly
   unstable.** Callers depend on a contract package only (D2); their tests meet the open
   behaviour scrambled (D4).

## 2. Packages and edges

### 2.1 Roles

The vocabulary is VOS02's (§0 and §3 there), widened from the kernel to the whole repository.

| Role | What it is | May depend on (every target, test and build edges included) |
|---|---|---|
| **Contract package** | Warrant source plus what is generated from it: per-language interfaces, contract vectors, doubles (VER36 §2, §3). No implementation. | Other contract packages only. |
| **Implementation package** | Realises one or more contracts. Kind `production`, `reference` or `any` (VOS02 §3.1). | Contract packages. |
| **Library** | Any other reusable package. If anything depends on it, it is itself split into a contract and an implementation. | Contract packages. |
| **Composition root** | An application (`code/programs/**`), a VOS02 profile, or an assembly that wires implementations together. | Anything, including implementations. |

**Precedent, today.** VOS02 §5.1: the spine's Cargo manifest "depends on contract crates and `core`
only", and implementations are named only in the profile's `impl Profile` block. KILN19 splits
`go/source-control` (the port) from `go/source-control-git` (the adapter). Neither is enforced
repository-wide.

### 2.2 The dependency rule (planned)

1. A package may depend on an implementation package only if it is a composition root, or if the
   dependency is the implementation's **own** test target, used only to run the shared contract
   suite and its own unit tests against itself.
2. No other edge may point at an implementation: not `[dependencies]`, `[dev-dependencies]` or
   `[build-dependencies]`; not a test package, fixture or benchmark of a library.
3. A `reference` implementation is an implementation like any other. It is not a test double and
   rule 1 applies to it unchanged.
4. **Enforcement** is a build-tool check over the declared graph, by role (a role field in package
   metadata, VER36 §9.2). Until a package declares a role it is *unclassified*: the check does not
   apply, and it gets no cutoff (§4.6).
5. **The ratchet.** The count of direct edges, test edges included, from anything that is not a
   composition root onto a package with an implementation role or onto an unclassified package
   with dependents, is committed as a baseline of sites (KILN18 §3.4's shape: a site is the edge
   `from → to` and its kind). It may only fall. Raising it needs the review that raises any KILN18
   baseline. Today `rust/lexer` alone has 179 such Cargo edges.

### 2.3 What callers' tests get

Callers' unit tests use doubles generated from the contract: a scriptable stub, a recording spy, a
mock, and a hostile double (VER36 §4). The real implementation is exercised by its own contract
suite and by the **integration tests of composition roots**, which wrap it in a generated
conformance shim (VER36 §4.4).

### 2.4 Rust: generic callers, monomorphised once

A Rust caller takes a type parameter bounded by the generated trait (`fn parse<L: Lexer>(lexer: &L,
..)`), or one associated type of a profile trait, as VOS02's spine does (`<P::Ready as
ReadySet>::insert`). The implementation is instantiated only at the composition root, so there is
no dynamic dispatch in hot paths, and a caller's compiled crate contains no implementation code.
The generated interface allows borrowed shapes (a token is a span into the source; VER36 §2.3).
Costs, stated: every monomorphisation moves to the root, so a root's build gets slower and the
type-parameter list grows with stack depth (mitigated by one profile trait with associated types);
error messages get longer.

### 2.5 Moving the grammar front ends in bulk (planned)

Most of `rust/lexer`'s dependents are generated grammar front ends. `grammar-tools compile-tokens`
emits each `_lexer_grammar.rs` (102 such files under `code/packages/rust` at `1310aee3da8`) as
struct literals of `grammar_tools` types, and 5 crates run the same compiler from `build.rs`. The
migration is a template change, not 179 hand edits:

1. `grammar-tools-contract` owns `TokenGrammar` and friends as generated, constructor-only types
   (VER36 §3.2). The `compile-tokens` template emits constructor calls against it. Regenerating
   moves every `_grammar.rs` at once.
2. A front end stops wrapping the engine. It exports its grammar value and, where it has one, its
   own contract (for example a `json-lexer-contract` whose `tokenize` is generic over the engine).
   Its `Cargo.toml` loses `lexer` and gains `lexer-contract`; one codemod does this for every crate
   whose `lib.rs` follows the `twig-lexer` pattern, and the rest are listed by the ratchet.
3. A front end's existing tests ("this JSON text lexes to these tokens") are tests of *engine plus
   grammar*. They cannot run against a double. They become literal vectors owned by the front end
   and registered with the engine's contract suite (VER36 §6), so an engine change runs every
   grammar's vectors in one test binary instead of rebuilding a hundred crates.

## 3. The interface digest

### 3.1 Definition (planned)

For a contract package `K`, on a configuration `t` (§3.3):

```
I(K, t) = SHA-256( "kiln-interface/2"
                 ‖ canonical(Warrant source of K)
                 ‖ for each language L, in name order: bytes(generated interface of K for L, t)
                 ‖ bytes(every contract-vector file of K)
                 ‖ bytes(every file K's contract suite reads)             -- traced, §3.4
                 ‖ for each foreign item reachable from K's surface: I_item(item) )   -- §4.4
```

- **Generated output is hashed byte-exact**, after generation. A change to the generator that does
  not change these bytes does not change `I`.
- **Canonicalisation is token-level and applies to Warrant source only.** It removes comments
  (except doc references the generator copies into output, which are then hashed as output) and
  layout. It never normalises a literal, a vector, a data file, or a toolchain directive.
- **Vectors and data are hashed byte-exact.** A changed expected output is a changed interface.

### 3.2 Unknown

`I(K, t)` is **unknown** whenever any input cannot be computed: no generator for a language the
package publishes, a generator failure, a traced read that is not declared, a missing or unreadable
base digest, a missing per-configuration digest, or a contract **newly added at head** (it has no
base digest). Unknown is never "unchanged": it verifies the full uncut closure of the package.

### 3.3 Per configuration

The digest is computed per operating system, Cargo feature set, build profile and target, because a
generated interface may differ per `cfg`. Because generation is a pure text transform of the
Warrant source, every configuration's digest is computed on the Linux detect job; no Windows runner
is needed. Budget: the generator must emit a contract's outputs for all configurations in under one
second, and detect's whole digest pass must stay under 60 s at today's ~6,450 packages. A package
whose configuration count would break the budget gets unknown, and the report says so.

### 3.4 Traced reads (planned)

A contract package is eligible for cutoff only once its suite's reads are traced (KILN04; KILN18
§4.1 level H1) and equal its declared inputs. The build tool's `repository_inputs.go` table is
hand-written **today**, and Rust sources mentioning `code/grammars` by relative path are common (the
review counted 236; a grep at `1310aee3da8` finds 208 files mentioning `grammars`), so a declared
read set cannot yet be trusted alone.

## 4. What a change verifies

### 4.1 The table (planned)

| What changed | `verify_set` |
|---|---|
| An implementation package `P` | `P`, its contract suite (with every registered consumer vector, VER36 §6), and the composition roots that depend on `P`, which run their integration tests through the conformance shim. Nothing else can depend on `P` (§2.2). |
| A contract package `K`, digest unchanged | `K`'s own checks (regeneration, vectors against every double, VER36 §4.5). |
| A contract package `K`, digest changed | `K`; every implementation of `K`; every **direct** caller of `K`. A caller `C` is then treated as changed: if `C` is itself behind a contract `K'`, propagation continues only if `I(K')` changed. |
| The Warrant generator or the doubles generator | Regenerate every contract with the head generator. Each contract whose output bytes differ from the base output is a changed contract. If none differs, nothing downstream is verified. |
| A build-time edge: `[build-dependencies]`, a proc-macro, a generator run by `build.rs`, `include!` (§4.3) | Keyed on the full source digest of the build-time package. Interface cutoff never applies. |
| A global input (§7.2) | Cutoff disabled for the run: the uncut closure. |
| Anything unknown (§3.2) or unclassified (§2.2) | The uncut closure of that package, as today. |
| Files the pull request itself edits | Their packages are always in the set. |

For #21934 after the pilot (§12), a change to `lexer-impl` verifies `lexer-impl`, its contract
suite and the composition roots that wire it. At `1310aee3da8` eight Rust programs depend
transitively on `rust/lexer` (`closurec`, `mermaid-to-diagram-ir`, `mosaic-dev`, `read-xlsx`,
`vault-pm-cli`, `vault-pm-cli-drill`, `vos-link`, `vos-model-sat`); wasm and Mosaic wrappers that
link the crate are composition roots too and are counted when the pilot classifies them.

### 4.2 Additions are not free (review C2)

r1's rule "purely additive changes verify nobody" is **deleted**. In every lane, adding to a
hand-written public surface can break a caller: a new `pub` field breaks struct literals and
exhaustive patterns; an inherent method shadows a trait method; a new trait method makes calls
ambiguous (E0034); a new impl breaks inference or overlaps (E0119); `Deref`, `#[deprecated]` and
`#[must_use]` fail `clippy -D warnings`; in Go a new `String()`, `Error()` or `MarshalJSON` changes
formatting, a new embedded method is ambiguous, a new field breaks unkeyed literals or
comparability; in TypeScript a new member conflicts structurally, a `then` makes a value thenable,
`toJSON` changes serialisation, `export *` silently drops ambiguous names; in Python a new dunder
or dataclass field changes construction and protocol behaviour.

Under contract packages the generator controls the shape (VER36 §3.2): no public fields,
constructor-only types, `#[non_exhaustive]` codes, a forbidden-name list per language, no `Deref`,
no `export *`, no glob re-exports. **r2 rule: any digest change verifies direct callers**,
additions included. VER36 §3.3 classifies which additions become caller-invisible once the shape
rules and their negative controls are live; moving a class of addition out of the caller set is a
later, separate change to this table, per class, with its evidence.

### 4.3 Build-time execution (review H3)

Where `P` runs while `C` is being built (a build-dependency, a proc-macro, a code generator, a
file `include!`d from `P`), `C`'s build depends on everything `P` does, not on `P`'s interface.
Those edges are keyed on `P`'s full source digest. Five Rust crates have `grammar-tools` as a
`[build-dependency]` today and run its compiler from `build.rs`. The contract generator is such an
edge for every contract package; it gets **output cutoff** instead (§4.1, generator row), which is
sound only because the generated bytes are captured and compared and the build consumes exactly
those bytes (§7.3). Any other build-time edge may gain output cutoff later, once it is traced and
its whole effect (files, `cargo:` directives, environment) is captured; until then, none.

### 4.4 Re-exports (review H2)

A contract that names another contract's type (`Token` from `lexer-contract`) refers to it; it
never copies or re-publishes it (VER04n OF2 already forbids re-publishing a foreign handle). Its
digest includes the item digest of every foreign item reachable from its surface, transitively, so
a change to `lexer-contract::Token` changes the digest of every contract that exposes `Token`.
For the fallback (§10), the same rule applies to `pub use`: `mccarthy-lisp-lexer` and `twig-lexer`
re-export `lexer::token::LexerError` today, so their digests must include that item's.

## 5. What cutoff claims

### 5.1 Soundness, stated honestly (review C1)

r1 said a skipped dependent's tests "could not have failed". That was false: dependents' tests are
today the real test suite of the lexer. r2 claims less:

> Skipping a caller is sound **to the extent that the contract subsumes what the caller's tests
> observe across the boundary**.

Under the dependency rule the caller's tests observe only a double, so the question becomes whether
the real implementation does what the doubles promise. Three mechanisms carry it, all in VER36:

1. **Contract vectors run against the real implementation and against every generated double**
   (VER36 §4.5), so a double never promises what the real one does not do.
2. **Consumer-recorded vectors** (VER36 §6): what callers scripted into stubs, and what
   composition-root integration runs saw, become literal vectors owned by the consumer and
   replayed against head `P`.
3. **A mutation gate** (VER36 §7), not item coverage: mutants of `P` that keep its digest must be
   killed by the contract suite alone.

Expectations in all three are literal data, never computed by calling `P`.

### 5.2 Hyrum's law: open behaviour is varied (planned)

r1's perturbation mode is **removed**. It needed a `cfg` or feature on the real implementation and
an ambient seed. Instead (VER36 §2.5 and §4):

- the contract decides every observable dimension: each collection result is `ordered` (order
  stated, checked by vectors) or `unordered`, and the same for error precedence, message text,
  display text, callback order and count, sort ties, identity and aliasing, float formatting, and
  async timing; nothing is "unspecified but stable";
- generated doubles vary every open dimension, per call, from an injected seed: deterministic
  adversarial schedules first, then a fixed set of `K` seeds in pull requests and fresh seeds in
  full builds;
- at composition roots the conformance shim checks the real outputs and re-scrambles open
  dimensions, which catches applications relying on the real code's incidental order;
- a seed-dependent failure is a reliance bug: never retried away or quarantined.

### 5.3 What this does not make impossible

O1 asks for Hyrum's law to be impossible. This spec claims only that **reliance on a declared-open
dimension fails in the caller's own pull request**. VER36 §4.6 maps each remaining route (reliance
no test observes, performance, panics, unenumerated dimensions, side channels) to the layer that
covers it or records it as a gap.

## 6. `verify_set` and the affected set (review H5)

The plan gains `verify_set` beside `affected_packages`; `affected_packages` keeps its meaning
(**today**: the uncut closure). Only the PR build job reads `verify_set`. These keep the uncut
closure:

- `affected_packages` itself, and every `cigates` decision (`internal/cigates/cigates.go` reads
  the change against `code/specs/data/ci-gates.json`): Miri, the Windows acceptance rows,
  Mosaic native acceptance, `safex-rust-qualification` and every other gate;
- repository-input consumers, fixture seeds, dev-dependent triggers and prerequisite expansion;
- pushes to `main`, schedules and `workflow_dispatch` (§8).

Cutoff is disabled for the run by `-force`, by the `ci-full-build` label (**today** a forced full
build, `build-plan-sharding.md`), and by a new label `ci-no-cutoff` (**planned**). The plan
records, per package skipped, the reason and the digests compared.

## 7. The trust root (review H4)

### 7.1 Who judges

CI builds the build tool from the pull request's own checkout **today** (`ci.yml`, the `detect`
job, `go build -o ../../../../build-tool .`). A pull request could therefore change its own judge.
**Planned:** digests and cutoff decisions are computed by the build tool, canonicaliser, generator
and fallback extractor **of the base revision**. Head tools run only as subjects: a head generator
produces bytes that base tools compare (§4.1).

### 7.2 Global inputs disable cutoff

Any change to: the toolchain pins (`toolchain: "1.100.0"` in `ci.yml` and every other language's
pin); `code/packages/rust/Cargo.lock`; `code/packages/rust/.cargo/config.toml`; the workspace
`Cargo.toml`; a package's `BUILD` or `BUILD_<os>` (for that package and its closure); the
extractor, canonicaliser, generators, doubles library or build tool; the revocation list (§8.2).

### 7.3 Missing evidence

A missing base digest, a missing per-configuration digest or a newly added contract is unknown
(§3.2). An unreadable or malformed revocation list counts as **every contract revoked**. The build
job consumes exactly the generated bytes detect hashed, handed over by digest as an artifact; a
mismatch fails the build.

## 8. Escapes and governance

### 8.1 The uncut run on `main` (review H9)

Every push to `main` runs the **uncut** closure, sharded, off the pull-request critical path, on
every OS that has a PR leg. **Today** ordinary `main` pushes already run the incremental affected
build without shards (`build-plan-sharding.md`, "CI Shape"); this keeps them uncut and adds shards.
Per-merge runs attribute a failure to the merge whose cutoff skipped it.

### 8.2 An escape

An escape is a package that fails on `main` after cutoff skipped it in its pull request.

1. The build tool attributes it to the skipped edge from the recorded plans and files an issue
   labelled `cutoff-escape`.
2. The contract is added to the **revocation list**, a committed file
   (`code/specs/data/cutoff-revocations.json`, planned). A revoked contract gets no cutoff.
3. The escape is closed only by adding a contract vector that pins the behaviour, or by reverting
   `P`, **and** a passing uncut run. Never by disabling a test or exempting the caller. A lesson is
   recorded with `lessons.py`.

### 8.3 Contract laundering (review H6)

Attack: pull request 1 deletes vectors (callers are verified and still pass); pull request 2 changes
behaviour under an unchanged digest. Rules (detailed in VER36 §8):

- removing or weakening a vector needs CODEOWNERS approval plus a `contract-break` label, and
  revokes cutoff for that contract for the next 10 merges that touch it;
- consumer-recorded vectors are owned by the consumer; the contract's owner cannot delete them;
- a contract change that cannot be attributed to items marks **all** items changed;
- the digest covers every file the suite reads (§3.1, §3.4).

## 9. Where this lives

### 9.1 The build tool

`build-plan v2` gains, per package: role, digests per configuration (base and head), the cutoff
decision and its reason, and `verify_set` at plan level. The detect job computes them with base
tools (§7.1).

### 9.2 Kiln (review H8)

KILN08 §Scope "authorizes no execution skip, output restore, consumer cutoff, interface
compatibility claim", and KILN10 §Scope leaves "dependency cutoff" to separate work. This spec does
not change either. A **successor spec to KILN08** (not yet written) is needed, with these rules:

- only a **verification verdict** ("C's tests passed against contract digest d") may be keyed on
  interface digests;
- output bytes are always keyed on full source digests;
- a full build never accepts an interface-keyed hit.

KILN07, KILN08, KILN09 and KILN12 are not edited.

### 9.3 Deployment (review M6)

The 24 `deploy-*.yml` workflows build on pushes to `main` and do not run skipped tests. Cutoff
applies to `pull_request` events only, so a deploy always follows an uncut `main` run. `publish.yml`
runs the package's own BUILD, which is credited as that package's verification, never a dependent's.

## 10. The migration fallback: extracted surfaces

This section is r1's mechanism, kept **only** for packages not yet behind a contract package, and
marked as such in every plan record (`cutoff: fallback`). It is planned, eligible only for
classified packages with traced reads (§3.4), and every gap below makes the digest unknown.

### 10.1 Surface and digest

r1's §3.1 lists stand, with these additions (review M3): Rust layout (size, alignment, niches,
`repr`); `pub const fn` bodies; private generic helpers reachable from public generic or
`#[inline]` code; auto traits leaking through `impl Trait` and `async` returns; attributes. A
"generic" body is one with type or const parameters; lifetimes alone do not make it one. Go:
comparability, `copylocks`, exported variables. Python: `mock.patch` target strings that name the
package. An intermediate package's digest includes the item digests of every foreign item its
surface reaches (§4.4).

### 10.2 The reference index (review H1)

rustdoc JSON has no function bodies, and `syn` has no type information, so neither can build the
index. It needs type-checked HIR/THIR across **all** targets (lib, bins, tests, examples, benches,
doctests, intra-doc links) and every `cfg` configuration, plus transitive uses through generics and
re-exports. Options are open question Q2. A Python package whose code reaches another package by
dynamic attribute access, `getattr`, `importlib` or string `mock.patch` has an **unknown** index.

### 10.3 Enforcement status (review M1)

| Check | Status |
|---|---|
| Rust `pub(crate)` and Go `internal/` | today (the compilers) |
| A lint against new `#[doc(hidden)] pub` items | planned; none exists |
| TypeScript `exports` required, deep imports rejected | planned; 128 of 526 `package.json` files under `code/packages/typescript` declare `"exports"`, and there is no deep-import check |
| Python import linter | planned; none configured |
| `repo_inputs` restricted to declared published data | planned; the table is hand-written today, and `typescript/human-language-data/src/loader.ts` reads `code/learning/human-languages` by relative path |

### 10.4 Perturbation of the real implementation (review M2)

Under the fallback there are no generated doubles, so a fallback package gets no Hyrum defence of
its own, and its dependents get cutoff only when the mutation gate and shadow criteria (§12) hold
for it. r1's perturbation mode is not revived. If it ever is: never `cfg(test)` across crates
(it is not set for dependencies), only a Cargo feature or `--cfg` absent from release builds, with
the seed injected (CLAUDE.md rule 17). `LexerError` carries only `message`, `line` and `column`,
and `parser` asserts on `err.message.contains(..)` (`grammar_parser.rs` lines 3168, 3373, 3415),
so varying the message is a breaking change that must come first, as error codes (VER36 §2.4).

## 11. Known gaps

- Performance, memory and complexity are not contract (VER36 §4.6).
- `unsafe`, reflection and transmutes can read past any generated surface; the capability
  analyzer's reach rules (VER29 §8) are the planned check.
- Cutoff reasons about the declared graph; the build tool's BUILD validation (**today**,
  `-validate-build-files`) keeps declared and inferred dependencies equal.
- Composition roots are few (eight Rust programs for the lexer), so whole-system behaviour of `P`
  is exercised in few places. The mutation gate and consumer vectors exist for that reason.

## 12. Rollout

| Slice | What | Done when |
|---|---|---|
| **S0** | This spec and VER36 are approved by the owner. | Approved. |
| **S1** | Package roles in metadata; the dependency-rule check in report-only mode; the ratchet baseline committed. | The baseline is committed; a new edge onto an implementation fails with a negative control. |
| **S2** | `lexer-contract` pilot: Warrant contract, generated Rust interface, doubles and vectors (VER36 slices); `lexer` becomes `lexer-impl` and passes the vectors. | Vectors pass on the implementation and on every double; the doubles' variation finds or rules out reliance in `parser`. |
| **S3** | Digests, `verify_set` and the trust-root rules in the plan; **shadow mode**: compute decisions, build everything. | The shadow criteria below hold. |
| **S4** | Cutoff on for `lexer-contract` in pull-request CI, with escape handling. | A #21934-shaped change verifies only the implementation, its suite and the roots; a deliberate escape exercises revocation. |
| **S5+** | `parser-contract`, `grammar-tools-contract`, the front-end template move (§2.5); then other languages. | Per contract, as S2 to S4. |

**Shadow criteria (review H10).** Ten pull requests bound the escape rate only at about 30% (with
zero failures in `n` trials the 95% bound is about `3/n`). So, before S4:

1. count, on every pushed commit, dependents that shadow mode would have skipped and that failed;
2. replay the history of merged pull requests that touched the pilot crates, with their original
   bases;
3. inject `cargo-mutants` mutants of the implementation that pass its own tests and leave the
   digest unchanged; at least **95%** must be killed by the contract suite alone. `cargo-mutants`
   is not used in the repository today.

Together these must reach at least 300 trials with zero unexplained escapes. Until S4 lands for a
contract, every dependent is rebuilt, as today.

**In parallel:** Windows pull-request sharding is another pull request's work. It makes the
rebuilds cutoff cannot avoid fit in the job limit, and it is not replaced by this spec.

## 13. Open questions for the owner

| # | Question | Recommendation |
|---|---|---|
| Q1 | Is a contract package's generated interface code committed, or generated at build time? | **Generated at build time, never committed**, as the Kiln goal is for BUILD files. Digests are over the generated output (§3.1). Cost: an editor needs a local generate step, and detect must run the generator. |
| Q2 | The toolchain for the fallback reference index (§10.2): a pinned nightly with a `rustc_private` driver confined to detect, or rust-analyzer's SCIP index, or none? | Mostly moot: contract packages need no compiler introspection. Recommend **none**: packages not behind a contract keep today's full closure, and effort goes to contracts. Revisit only if migration stalls. |
| Q3 | May an implementation depend directly on a small pure-value utility (`directed-graph`, `state-machine`)? | No permanent exception. During migration such edges are counted by the ratchet; the target is a contract, wired through a profile trait. |
| Q4 | Which composition roots count for the wasm and Mosaic wrappers of Rust crates? | Classify them as composition roots in S1; they link implementations by design. |
| Q5 | Should additions that the generator's shape rules make caller-invisible stop verifying callers? | Not in r2. Decide per class after the shape rules' negative controls are live (§4.2). |

## 14. Review response

| Finding | Where answered |
|---|---|
| C1 soundness | §5.1; VER36 §4.5, §6, §7 |
| C2 additions | §4.2; VER36 §3.2, §3.3 |
| H1 reference index | §10.2 (fallback only); Q2 |
| H2 foreign items, re-exports | §4.4; §10.1 |
| H3 build-time execution | §4.3; §4.1 |
| H4 global inputs, trust root | §7 |
| H5 separate `verify_set` | §6 |
| H6 contract laundering | §8.3; VER36 §8 |
| H7 canonicalisation | §3.1 |
| H8 KILN08, KILN10 | §9.2 |
| H9 escapes, uncut `main` | §8.1, §8.2 |
| H10 shadow statistics | §12 |
| M1 enforcement marked planned | §10.3, §3.4 |
| M2 perturbation | §5.2, §10.4; VER36 §4 (doubles replace it; no `cfg` on the implementation) |
| M3 surface gaps | §10.1; VER36 §3.4 (what remains under contracts) |
| M4 per-configuration digest | §3.3 |
| M5 unknown | §3.2 |
| M6 deploy workflows | §9.3 |
| LOW counts | §1.2 |
| LOW "4 packages" versus "three crates" | §1.1 |
| LOW rustdoc has no bodies | §10.2 |

## 15. Change record

- **r1** (`f1c2c53d253`): interfaces extracted from code; contract suites inside packages;
  perturbation mode; "additions verify nobody".
- **r2** (this revision): contract packages written in Warrant and the dependency rule are the
  mechanism (O3, O4, O5); doubles with varied open dimensions replace perturbation (O6); the
  additive rule is deleted (C2); the soundness claim is weakened (C1); `verify_set`, base-revision
  tools, escape and laundering rules added; r1's extractor kept as a marked migration fallback.
