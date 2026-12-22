# KILN21 — Rebuild only what can see the change

| | |
|---|---|
| **Status** | Draft. Specification only; nothing here is implemented yet. |
| **Owner** | The build-tool / Kiln lane. |
| **Applies to** | The Go build tool's change detection (`code/programs/go/build-tool`), and later Kiln's action keys (KILN00, KILN10). |
| **Related** | KILN18 §3.5.1 (Hyrum's law and `fmt`), KILN19 (narrow ports), CLAUDE.md rules 16–19 (narrow interfaces, capabilities, defence in depth), `build-plan-sharding.md`. |

## 1. Why

A change to a package deep in the graph makes CI rebuild and retest everything that depends on it,
whether or not any of those packages could observe the change.

### 1.1 The case that prompted this

Pull request #21934 changed three shared Rust crates: `rust/lexer`, `rust/parser` and
`rust/grammar-tools`.

- **The change.** It was internal work plus new functions (incremental re-lexing) that no existing
  caller uses.
- **What detect computed.** "4 packages changed, 985 affected".
- **What Windows did.** The Windows leg built 879 of those packages in one job: 801 Rust crates,
  45 wasm packages, 29 Mosaic packages and 4 others.
- **Where it stopped.** The job reached GitHub's 6-hour limit after 5 h 22 min of building and was
  cancelled at about 99%. That happened on two runs.
- **What it could have caught.** None of the dependents uses the new functions. None could see
  the internal changes except through behaviour that those crates' own tests already pin.

### 1.2 The cost in the dependency graph

The repository has about 6,450 packages: 6,448 in `-emit-kiln-graph` on 2026-12-22, and 6,467 in #21934's detect job.

| Package | Direct dependents | Transitive dependents |
|---|---:|---:|
| `rust/lexer` | 344 | 828 |
| `rust/parser` | 309 | 772 |
| `rust/grammar-tools` | 311 | 830 |
| `rust/json-lexer` (one hop down) | — | 516 |

Every edit to one of these crates, however small, costs one of these rebuilds. That cost does not
depend on whether anything a dependent can observe has changed.

### 1.3 Why the rebuild is a symptom, not the problem

Rebuilding every dependent is the only safe policy as long as a dependent may rely on *anything* a
package does:

- the text of its errors;
- the order of a map it returns;
- a field reached through reflection;
- a file under its `src/` directory.

That is Hyrum's law: "with a sufficient number of users of an API, all observable behaviours of
your system will be depended on by somebody". If every observable behaviour is depended on, every
change is a breaking change, and every dependent must be retested.

So this specification does two things, and the first is useless without the second:

1. **Cutoff.** It defines the interface of a package. The build tool may then stop propagating a
   change at any package whose interface did not change.
2. **Hyrum's law has nothing to grow on.** It makes the interface the *only* thing a dependent can
   observe or rely on. Anything outside it is unreachable or deliberately unstable, so relying on it
   fails immediately, in the dependent's own pull request.

## 2. The rule

This is the owner's rule, 2026-12-22:

> When the lexer changes public API, the only thing that should be rebuilt are the people updating
> or consuming the new API. And each of those packages should have their own public API if they
> choose to expose one — as long as that public API hasn't changed, the callers of the package that
> consumes the lexer do not have to be rebuilt.

Stated precisely, it is early cutoff at every edge of the graph.

1. **A changed package `P` is always verified.** It is built, its own tests run, and its contract
   suite (§3.2) runs.
2. **Then compare `P`'s interface digest `I(P)` (§3.3) with the base revision's.**
   - **Unchanged:** the change stops at `P`. None of `P`'s dependents is rebuilt or retested.
   - **Changed:** the build tool works out which interface items changed: added, removed, or
     changed in signature or contract. The packages that must be verified next are those that
     **reference a removed or changed item** (§4). A package that references only items that did not
     change is not verified.
3. **Each package verified in step 2 is treated like `P`.**
   - It is rebuilt and its tests and contract suite run.
   - If its own interface digest is unchanged, propagation stops there.
   - If it changed, step 2 repeats from it.
4. **Packages the pull request itself edits are verified in any case.** This covers the packages
   "updating or consuming the new API" in the same change.
5. **Adding items only changes no one else.** A purely additive interface change, such as new
   functions or new optional fields, has no existing referents. So it verifies nobody beyond `P` and
   the packages that the pull request itself edits.

For #21934 under this rule, CI verifies only the three crates and any package the pull request
edited. It does not verify 879 packages.

### 2.1 What is and is not skipped

Cutoff skips **verification**: building and testing a dependent to decide whether a pull request
may merge. It never skips building what gets shipped.

- A release, a publish or a deployment always builds each artifact against the current revision of
  every dependency.
- In a compiled language, a dependent's binary contains its dependencies' code, and generic code in
  particular is instantiated inside the dependent. The binary a skipped dependent would have
  produced is never reused.
- The claim is narrower: re-running the dependent's tests could not have failed, because they can
  observe only the interface, and the interface is verified at `P` (§5).

## 3. What an interface is

A package's interface has two halves, and the digest covers both.

### 3.1 The API surface

The API surface is every item a dependent can name, together with everything about that item which
the compiler or runtime lets a dependent depend on. The surface is **generated from the code**,
never hand-written, so it cannot drift from what the package really exposes.

What it includes depends on the language.

**Rust**
- Every item reachable as `pub` from the crate root, including re-exports.
- Signatures, trait impls, and auto traits: whether a type is `Send`, `Sync`, `Unpin` and so on is
  observable.
- Variant and field sets, and `#[non_exhaustive]`.
- The **bodies** of exported `macro_rules!`, of `const` and `static` initialisers, of exported
  generic functions and methods, and of `#[inline]` items. These are instantiated or evaluated
  inside the dependent, so their bodies are interface.

**Go**
- Exported identifiers and their types, method sets and constants.
- The bodies of exported generic functions.
- Exported variables, as types only.

**TypeScript and JavaScript**
- The emitted `.d.ts` of every entry point in the `package.json` `exports` map.

**Python**
- The stubs (`.pyi`) of the names in each public module's `__all__`.

**Every other language** follows the same principle: what a dependent can name, plus what the
toolchain copies into the dependent. Each language's extractor is its own slice (§8), with its gaps
recorded.

### 3.2 The behavioural contract

Types do not say what a function does. Each package with dependents owns a **contract suite**:
tests, normally golden vectors (input → expected output, or input → expected error code), that state
the behaviour dependents may rely on.

- **Location.** The contract suite lives in the package, under a `contract/` test directory or a
  language's equivalent marker. It is listed in the package's metadata, so the build tool can find
  it, run it and hash it.
- **It is the specification.** Behaviour the contract does not state is **unspecified**, and §5
  makes it unusable.
- **It must cover the surface.** A coverage gate (§5.3) requires every exported item to be reached
  by at least one contract test. An exported item with no contract is a build error.

### 3.3 The interface digest

```
I(P) = SHA-256( "kiln-interface/1" ‖ canonical(API surface of P)
                                    ‖ canonical(contract suite of P) )
```

- `canonical(...)` sorts items by their path within the package and normalises whitespace and
  comments.
  - Doc comments are excluded: changing documentation is not an interface change.
  - The contract suite is hashed as its source plus its golden vector files, so changing an expected
    output is an interface change.
- The digest is computed per operating system. A `cfg(windows)` item is part of the Windows
  interface only. This follows the per-OS dependency lists already in the build graph.
- If anything needed for `I(P)` cannot be computed, `I(P)` is **unknown**, and an unknown digest
  propagates to every dependent, as today. Some causes:
  - no extractor exists for the language yet;
  - the extractor failed;
  - the package has no contract suite.

  Cutoff is an optimisation granted by evidence. When the evidence is missing, the result is never
  "unchanged".

## 4. Which dependents an interface change reaches

When `I(P)` changes, the extractor emits a list of interface items, each with its own item digest,
and the build tool diffs that list against the base revision. A changed item is one that was added,
removed, or whose own digest changed. The digest of a type item includes its fields, variants and
the impls that the surface lists.

**The reference index.** For each package `C`, the reference index records which of its
dependencies' items `C` names. It is produced by the same extractor run on `C`'s own source: imports,
paths and method calls that resolve to a dependency item. `C` must be verified when any of the
following holds.

1. `C` references a removed or changed item of `P`.
2. `C` references an item whose meaning depends on a changed item. Examples:
   - a method on a changed type;
   - a trait whose impl set changed;
   - a glob import (`use p::*`) of a module whose item set changed. A glob import references every
     item in the module.
3. `C`'s reference index is unknown, because the extractor could not resolve `C`'s references. Then
   `C` is verified, which is the conservative fallback.

**Not reached:** a dependent that references nothing that changed.

**Reached:** a dependent that only *could* observe a change, through method resolution or glob
imports, is treated as observing it.

## 5. Making Hyrum's law structurally impossible

Cutoff is only sound if a dependent cannot rely on anything outside `I(P)`. Each of the following
layers closes one route. No layer is trusted alone, following CLAUDE.md rule 19: each is tested with
negative controls, and its known gaps are written down (§7).

### 5.1 A dependent can name only the surface

This is static, at build time.

| Language | Mechanism |
|---|---|
| Rust | Only `pub` items reachable from the crate root are surface. `#[doc(hidden)] pub` items are treated as surface (they are nameable), so packages must not use them to hide internals. A lint rejects new `#[doc(hidden)]` exports. Internals are `pub(crate)`. |
| Go | Internals live under `internal/`. The toolchain already forbids importing them from outside the module. |
| TypeScript | `package.json` `exports` is required for any package with dependents. Deep imports (`pkg/src/...`) are rejected by the build tool's import check. |
| Python | Dependents may import only names in a public module's `__all__`. An import-linter rule rejects `pkg._private` and names that are not in `__all__`. |
| Others | Per-language slice. Until one lands, that language's packages have an unknown digest (§3.3) and get no cutoff. |

**Repository files.** A package must not read another package's files through `repo_inputs`. The
only exception is data that the owning package declares as published, such as grammar files or
fixture vectors, and that data is then part of the owner's contract. The build tool already knows
every package's `repo_inputs`, so this check is mechanical.

### 5.2 Unspecified behaviour is unstable on purpose

A dependent's test that asserts on behaviour the contract does not state must fail in the
dependent's own pull request, not years later. Builds therefore run tests in a **perturbation mode**,
in which each package randomises the unspecified behaviour it controls, seeded per run and printed
for reproduction:

| Unspecified behaviour | Perturbation |
|---|---|
| Order of results from unordered collections | shuffled |
| Error message text | Prefixed with a per-run nonce, or with the words reordered by locale. Only typed error codes and fields are contract; message text is not. This matches KILN18 §3.5.1 ("A caller that gets a value branches on the value") and the repository's move of message strings into `messages.go` constants. |
| `Debug`, `repr` and `String()` output of non-contract types | prefixed with a nonce |
| Hash seeds, map iteration | randomised (Go already does this; Python `PYTHONHASHSEED`) |
| Timing and scheduling of concurrent results | Jittered where the package controls a scheduler. Otherwise a known gap (§7). |

A package opts into perturbation per behaviour through a shared, language-neutral helper; each
language gets the same small API. A package with dependents must perturb every behaviour in the
table that it has. The contract-coverage gate (§5.3) checks this through the package's declared
perturbation list.

### 5.3 The contract covers the surface

These gates are mechanical.

- Every exported item is exercised by at least one contract test. This is measured by running the
  contract suite with coverage and mapping covered code to surface items.
- Every error code a public function can return has a contract case.
- Golden vectors are files. Changing a vector changes `I(P)`, so a behaviour change is an interface
  change, and §4 reaches its referents.

### 5.4 Escapes become contract fixes

Some behaviour reliance is too subtle for the layers above, for example performance and timing. The
existing builds act as a safety net:

- the 6-hourly 15-shard Linux full build;
- the daily cross-OS full build (`build-plan-sharding.md`, "Cross-OS daily full build").

If a dependent fails there after a cutoff skipped it in a pull request, that is a **cutoff escape**,
and it is handled like this:

1. The build tool attributes the failure to the skipped edge (`P` → `C`) from the plans it recorded.
2. An issue labelled `cutoff-escape` is filed automatically, naming `P`, `C` and the behaviour.
3. **Until the issue is closed, cutoff is revoked for `P`.** `P`'s changes propagate to all
   dependents again.
4. The fix is to add the missing contract test to `P` (the behaviour becomes contract, so `I(P)`
   pins it), or to fix `C` to stop relying on unspecified behaviour. A lesson is recorded with
   `lessons.py`.

An escape is never closed by turning off a test or by exempting `C`.

## 6. Where this lives

1. **The Go build tool.** It is the primary CI tool today.
   - Its plan (`build-plan v2`) gains, for each package, the interface digest, the item list, the
     reference index and the cutoff decision, each with its reason.
   - The detect job computes them for the base revision and the head revision.
2. **Kiln.** A verification action of `C` is keyed (KILN10) on the interface digests of its
   dependencies, not their source digests. Cutoff then falls out of action-key equality, and the
   verified output CAS (KILN08) replays `C`'s earlier verification. This is the end state. The build
   tool's version is the stepping stone, and it uses the same digests.

## 7. Known gaps and assumptions

These are stated, not hidden, following CLAUDE.md rule 19.

- **Performance, memory use and timing are not contract.** A dependent that relies on `P` being
  fast enough can break with no interface change. The full build is the only check; §5.4 handles
  what it finds.
- **Concurrency.** Interleavings a package does not control cannot be perturbed.
- **Unsafe and reflection.** Rust `unsafe` transmutes, Go `reflect` and `unsafe`, Python
  `inspect` and attribute access on private names, and JavaScript property enumeration can all read
  past the surface. The per-language slices add analysis that rejects these against another
  package's types. Until that exists, such uses are a recorded gap per language.
- **Rust surface extraction on the pinned stable toolchain.** CI uses Rust 1.100.0, and rustdoc's
  JSON output is unstable there. The options are open question Q1.
- **Build scripts and procedural macros** (`build.rs`, proc-macro crates) run code at the
  dependent's build time. A change to a proc-macro crate, or to anything a `build.rs` reads, makes
  `I(P)` unknown until a slice models them.
- **Cutoff reasons about the graph as declared.** The build tool's existing BUILD-file validation
  must keep declared dependencies equal to real ones; an undeclared dependency is already a build
  error.

## 8. Rollout

Each slice is one pull request. Each is shadowed before it is trusted.

| Slice | What | Done when |
|---|---|---|
| S1 | This specification. | Merged. |
| S2 | Rust surface extractor and interface digest for `rust/lexer`, `rust/parser` and `rust/grammar-tools`, plus their contract suites. | `I(P)` is stable across no-op changes (doc comments, private refactors) and changes on surface and contract changes. Negative controls for both. |
| S3 | **Shadow mode.** The detect job computes cutoff decisions for the three crates and records what it *would* skip, but still builds everything. | Over at least 10 pull requests touching them and 4 full builds, zero dependents that shadow mode would have skipped fail. Every disagreement is investigated. |
| S4 | §5.1 surface enforcement and §5.2 perturbation for the three crates and their direct dependents. | The lint, import and `repo_inputs` checks reject each forbidden route, each with a negative control. Perturbation finds or rules out existing reliance in the 344 direct dependents, and any found is fixed. |
| S5 | **Enable cutoff in pull-request CI** for the three crates, with §5.4 escape handling. | A #21934-shaped change verifies only the crates it edits. The escape issue and revocation are exercised by a deliberate test escape. |
| S6+ | The same slices, one language at a time: Go, then TypeScript, then Python, then the rest. Each extends the reference index and enforcement table. | Per slice, as for S2–S5. |

Until S5 lands for a package, its behaviour is exactly today's: every dependent is rebuilt. Missing
cutoff is never reported as a pass.

**Separately, and in parallel:** adaptive pull-request sharding for Windows
(`build-plan-sharding.md`). This makes the rebuilds that cutoff cannot avoid fit inside the job
limit, and it is not a replacement for cutoff.

## 9. Open questions

- **Q1. The Rust surface extractor.** Which of these?
  - (a) rustdoc JSON from a pinned nightly, run only in the detect job;
  - (b) the same through `RUSTC_BOOTSTRAP=1` on the pinned stable toolchain;
  - (c) an extractor built on a Rust parser crate such as `syn` (`syn` is already in
    `code/packages/rust/Cargo.lock`), with name resolution done by the extractor.

  (a) and (b) see exactly what the compiler sees, and (c) is a re-implementation. Recommended: (a),
  because rustdoc is the compiler's own view and the nightly is confined to one job that ships
  nothing. This needs a toolchain-policy decision.
- **Q2. Contract suites for packages with no dependents.** Recommended: not required. Leaf
  packages need no cutoff.
- **Q3. Perturbation in local development.** Recommended: on by default in tests, with the seed
  printed, so a developer hits reliance locally before CI does.
