# REPO01: Move the human-languages curriculum into its own repository

## Status

The three import stages are recorded in Phase 2. Use the evidence required by
each phase to determine whether it is complete. Phase 1b governs publication
of the shared packages, and Phase 3 governs adoption of those releases.

## Why

The human-languages curriculum is a self-contained personal curriculum: 23
language tracks, the books built from them, and the TypeScript tooling that
validates and generates them. It shares almost nothing with the rest of this
repository, but it dominates its size and shapes its CI.

Measured on main at `7a37d0e6a8` (2026-12-25):

| Measure | Value |
|---|---|
| Tracked files under `code/learning/human-languages/` | 312,969 of 422,690 (74%) |
| Size of that directory on disk | about 1.7 GB (about 740 MB in git) |
| Specs that belong to it (`HL*`, `book-*`, `CI-books-*`, `human-language-books-*`) | 136 `HL*` specs plus about 12 others |
| Lessons in `lessons.d/` that mention it | about 250 of 3,230 |
| Dedicated workflows | 4 (`human-languages-books.yml`, `human-languages-books-macos.yml`, `human-language-data-macos-full.yml`, `retire-language-ladder.yml`) |
| References in `ci.yml` | about 24 lines, including the whole lean sparse-checkout scheme |
| Files outside the curriculum that name it | about 100 |
| Commits on main that touched the corpus, in the last 300 | about 0; the last was 2026-12-09 |
| Required status checks it owns on main | `Human Languages Books gate` (one of two) |

Most of the CI weight exists only to keep the corpus out of jobs that do not
read it: a non-cone sparse checkout (`LEAN_SPARSE_PATTERNS`), the
`human-language-corpus` gate in `code/specs/data/ci-gates.json`, a mojibake
scan that only the full-tree job can run, and a second required check. Moving
the curriculum out deletes all of that instead of maintaining it.

## Decisions already made

These came from the repository owner and are not open:

1. **The new repository starts as a read-only copy.** This repository stays
   the source of truth while the new one is built and proven. Nothing is
   deleted here until the new repository builds and publishes every book on
   its own.
2. **Deletion here comes last.** Removing the corpus and every check that
   exists for it is the final phase, after cutover.
3. **Shared tooling is extracted first.** `doc-shard-cli`, and anything else
   the rest of this repository needs from the human-language packages, moves
   into its own package here.
4. **Shared packages are published from this repository and consumed by the
   new one.** The new repository depends on published npm versions, not on
   copies it edits.
5. **The books get their own GitHub Pages site** in the new repository, for
   reading and downloading the PDFs.
6. **Nothing is published from this repository without exhaustive
   validation.** No package goes to npm, and the new repository consumes
   none, until it has passed the validation campaign in Phase 1b and the
   existing VER31 release gate. That includes a hardware-key-signed tag and
   the owner's approval of the `release` environment. The migration starts
   slowly and waits for validation, not the other way round. Until a package
   is published, the read-only copy carries a copy of it (Phase 2), and the
   new repository cannot switch to it (Phase 3).
7. **First-party packages depend on each other's sources in this repository,
   but a published package ships with its first-party dependencies inlined.**
   It names no other package on the registry. The goal is containment:
   compromising one published package must not compromise everything that
   depends on it. See "Publishing with first-party dependencies inlined"
   below. This also answers VER31a open item O1 ("Does a first-party
   published dependency satisfy F8, or must it be vendored?") for every lane:
   inline it.

## What moves and what stays

### Moves to the new repository

| Path | What it is |
|---|---|
| `code/learning/human-languages/` (except `_fonts/` files noted below) | The corpus: 23 tracks, `core/`, `data/`, `concepts/`, `_shared/`, `_assets/`, `BACKLOG.d/` (489 shards) |
| `code/packages/typescript/human-language-data/` | Validator and generator for the corpus and books |
| `code/packages/typescript/script-ductus/` | Stroke-order and script figure package |
| `code/programs/typescript/language-ladder/` | The retired practice app (see open question 3) |
| `code/specs/HL*.md`, `code/specs/book-*.md`, `code/specs/CI-books-*.md`, `code/specs/human-language-books-*.md` | Their specs |
| `.github/workflows/human-languages-books.yml`, `human-languages-books-macos.yml`, `human-language-data-macos-full.yml` | Book build, macOS build and full data test workflows |
| Book-only scripts in `code/scripts/` | `verify-human-languages.sh`, `build-books-locally.sh`, `check-book-compile.sh`, `check_book_tree_hygiene.py`, `check_books_action_pins.py`, `check_human_language_book_publication.py`, `build_human_language_book_catalog.py`, `human_language_hot_files.py`, `scan_latex_log_warnings.py`, and their tests under `code/scripts/tests/` |
| Lessons that are only about the curriculum or books | Copied with history; see Phase 4 for which are removed here |
| Open GitHub issues about the curriculum | Transferred with GitHub's issue transfer (about 89 open issues match "human language") |

### Stays here

| Item | Why |
|---|---|
| `doc-shard-cli` and its library | Repository-wide infrastructure: 34 of the 42 documents in `DOC_SHARD_PLANS` are outside the curriculum, and CLAUDE.md rule 12 tells every contributor to use it. Becomes its own package (Phase 1a). |
| `cli-builder`, `directed-graph`, `state-machine` | Shared source packages used by `doc-shard-cli`. Phase 1b qualifies and inlines their runtime closure into the `doc-shard-composition` npm artifact. |
| `paint-instructions`, `paint-vm`, `paint-vm-svg`, `pixel-container`, `test-bootstrap` | General packages the curriculum depends on. `paint-vm-svg` (with the other three inlined) and `test-bootstrap` are published from here, only after the Phase 1b validation campaign and the release gate. |
| `_fonts/NotoSansTamil-Static.ttf`, `_fonts/NotoSansJP-Subset.ttf` and their OFL licence | Test inputs for `rust/font-subset`, `rust/pdf` and `rust/glyph-parser`. Move to a neutral fixtures path (Phase 1c). |
| Releases of the books already published here (92) | Releases are immutable history. The new repository links to them. |
| Git history | No history rewrite here. See Risks. |
| Lessons that are general (CI, BUILD, TypeScript, security) even if a curriculum PR taught them | They apply to the rest of the repository. |
| The `/human-languages/books/` URL on this repository's Pages site | Kept as a redirect (Phase 3), because `code/sites/products/preserved-routes.txt` preserves it and outside links point to it. |

## Coupling found, and what to do about each

| Coupling | Where | Resolution |
|---|---|---|
| The repository-wide sharded-document tool lives inside the curriculum package | `code/packages/typescript/human-language-data/src/doc-shard-cli.ts`, `doc-shard.ts`, `doc-shard-legacy.ts` (about 2,000 lines), plus `constants.ts` and `manifest-path.ts` | Phase 1a: new package `code/packages/typescript/doc-shard` |
| `ci.yml` runs the shard check from the curriculum package | "Verify sharded documents rebuild" step, `cd code/packages/typescript/human-language-data` | Phase 1a: point it at the new package |
| Repo-wide shard guards run inside the books workflow | `doc_shard_globs` and `tracked_doc_monoliths` in the ungated `detect` job of `human-languages-books.yml` | Phase 1a: move them into an ungated `ci.yml` job, since they guard all 42 plans |
| `.gitignore` names the shard registry by its current path | `.gitignore` comment above the aggregate list | Phase 1a |
| `script-ductus` runs the shard CLI from its sibling | `script-ductus/package.json` `shard:docs`, `check:doc-shards` | Phase 1a: depend on `doc-shard` |
| CLAUDE.md rule 12 and about 15 lessons name the old path | `CLAUDE.md`, `lessons.d/*doc-shard*` | Phase 1a: update the rule; add one lesson about the move rather than editing old lessons |
| The curriculum depends on sibling packages through `file:` links | `human-language-data` and `script-ductus` BUILD files install `test-bootstrap`, `pixel-container`, `paint-instructions`, `paint-vm`, `paint-vm-svg`; `tsconfig.json` extends `../tsconfig.base.json` | Phase 1b qualifies the source closure and publishes the artifacts the destination needs. Phase 3 switches the new repository to those versions. |
| Rust font tests read the curriculum's fonts | `rust/font-subset/tests/fonttools_oracle.rs`, `rust/pdf/tests/embedded_font_gate.rs`, `rust/glyph-parser/tests/fixtures/oracle.txt`, `code/scripts/generate_glyph_oracle.py` | Phase 1c |
| The build-tool conformance corpus uses three curriculum files as a boundary fixture | `repository-human-language-grammar-cell-inputs` in `code/specs/fixtures/build-tool-v1/repository-source-input-boundary.json`; the case `source-collection-repository-direct-build-inputs.json`; generated copies in `code/programs/swift/build-tool/.../RepositorySourceInputBoundary.swift` and `code/programs/dotnet/build-tool-csharp/SourceInputRegistries.Generated.cs`; `ci-gate-selection-unrelated.json`; the `consumer-validation` job's sparse list | Phase 4: remove the entry, then `python3 code/scripts/build_tool_conformance.py sync-boundary` to regenerate the digests (pinned in about 27 files) |
| A required status check | Branch protection on main requires `Human Languages Books gate` | Phase 4: the owner removes it from branch protection when the deletion PR is ready. A workflow deleted in a PR does not run on that PR, so the check would never report and the PR could not merge. |
| Gate registry and lean checkout | `ci-gates.json` gate `human-language-corpus`; `LEAN_SPARSE_PATTERNS` and its uses in `ci.yml`; `code/specs/ci-gate-registry.md`; `code/scripts/ocaml_toolchain_lock.py` (generates the sparse expression); `test_human_language_corpus_consumers.py`, `test_ci_metadata_consumer_split.py` | Phase 4 |
| Data registries that list the packages | `code/specs/data/monkey-patching/allowlist.json` (22 entries; removing them only lowers the ratchet), `vitest-legacy/*` (3 files), `ci-package-durations.json`, `toolchain-pins.json`, `required-capabilities-v1-invalid-ledger.json`, `text-diagram-inventory.json`, `code/sites/data/portfolio-packages.json` | Phase 4 |
| Site and docs links | `README.md`, `code/learning/README.md`, `LICENSING.md`, `code/sites/landing-page/data/index.landing`, `code/sites/products/data/human-language-books.product`, `code/sites/products/claims.ts`, `code/programs/go/build-tool/products_docs_input.go` (names `HL00`), `code/scripts/project_inventory.py` (reads `core/languages.json`) | Phase 3 (links) and Phase 4 (inputs) |
| Git attributes and ignores | 26 lines in `.gitattributes`, about 50 lines in `.gitignore` | Phase 4 |
| Agent loop state | `.claude/hl-loop-state.json` | Phase 4: delete |

Historical records that mention the curriculum stay as they are: package
CHANGELOG.d shards, dated parity audits under `code/specs/package-parity-audits/`,
and the blog post `code/sites/blog/data/2026-12-08-rce-in-our-own-books-workflow.md`.

## Sequence

| Phase | Starts when | Can run alongside |
|---|---|---|
| 0. This spec | now | |
| 1a. `doc-shard` package here | Phase 0 merged | 1c, 2 |
| 1b. Validation campaign, then publication | 1a merged | 2 (for as long as it takes) |
| 1c. Shared test fonts | Phase 0 merged | 1a, 2 |
| 1d. Shared TypeScript verification and release readiness | Phase 0 merged | 1a, 1b, 1c, 2 |
| 2. Read-only copy | the owner has created the repository | 1a, 1b, 1c |
| 3. Cutover | 1d is merged, **every** package in 1b is published, and Phase 2's evidence holds | |
| 4. Delete here | Phase 3 done | |

Phase 2 can start early and run for a long time. Phase 3 is the only step that
depends on anything being published, and it does not start until 1b has
finished for every package.

## Phase 0: this spec

Commit this document. No other change.

## Phase 1: untangle the shared pieces here

This phase prepares the shared packages and release tooling while curriculum
work continues in `coding-adventures`.

### 1a. `doc-shard` becomes its own package

- Create `code/packages/typescript/doc-shard/` with `doc-shard.ts`,
  `doc-shard-cli.ts`, `doc-shard-legacy.ts` and only the parts of
  `constants.ts` and `manifest-path.ts` they use. Bring `doc-shard.test.ts`,
  `shard-cli.test.ts` and any other test that exercises only this code.
  Package name `@coding-adventures/doc-shard`, with `BUILD`, `BUILD_windows`,
  `README.md`, sharded `CHANGELOG.d/`, and a `required_capabilities.json`
  (it reads and writes repository files).
- Literate-programming and capability rules apply (CLAUDE.md rules 14, 17):
  the CLI is the application boundary that injects file access. The library
  takes it as a parameter.
- Use the repository's [CLI Builder](../packages/typescript/cli-builder/README.md)
  for argument parsing. Feed the injected parser a declarative command spec and
  preserve the existing `--shard`, `--unshard`, `--check`, `--backlog-id` and
  `--list` invocations, output and exit codes used by scripts and CI. Keep the
  repository root, document plans and scoped file access in the `doc-shard`
  CLI composition. The source builds install their declared dependencies in
  leaf-to-root order on every supported platform.
- Before the Phase 1b release, create the VER37 contract, implementation and
  composer boundaries for the tool. Publish the `doc-shard-cli` command as
  `@coding-adventures/doc-shard-composition`, whose justified source edges
  reach the CLI Builder implementation. The source library and other library
  consumers use contracts and injected ports. Verify the composed binary from
  the installed npm launcher with a destination-owned checkout root and plan
  set and an empty runtime dependency map.
- `DOC_SHARD_PLANS` moves with it, including the eight curriculum plans for
  now. They are removed in Phase 4.
- `human-language-data` and `script-ductus` depend on `doc-shard` through a
  `file:` link, like any other sibling. `human-language-data` keeps
  re-exporting what its own code imports, so its public API does not change.
- `ci.yml` "Verify sharded documents rebuild" builds and runs the new
  package.
- Keep the Books guards active while the standalone package is qualified.
  Move the guards into required general CI once an owner-controlled check can
  enforce the shard registry on every pull request.
- Update CLAUDE.md rule 12 and the `.gitignore` comment after the pilot evidence
  and owner review. Add one lesson recording the move.

#### Shard guard cutover

The guard protects append-only history and keeps rendered aggregates out of
Git. Its authoritative input is a canonical data-only inventory of registered
paths and their deletion policy. Land the inventory while the Books guard is
still active. The standalone CLI and its tests must agree with the inventory.

The owner-controlled required-check configuration binds the verdict to a
workflow, verifier, and migration policy from a protected immutable revision.
The check loads its executable code from that revision and reads candidate
contents as Git data.

On a pull request, the required CI gate reads the inventory from the immutable
base commit and the exact proposed merge tree. It validates both inventories
in the trusted verifier. Both inventories must have unique repository-relative
Markdown paths with literal path components. Unknown or
malformed policy values, invalid revisions, and failed inventory reads fail the
gate. On a push to `main`, the gate checks tracked aggregates against the
inventory at the checked commit.

Every existing protected path remains covered even when the candidate changes
the registry. Reject deletion of append-only shards, including renames, and
check the exact Git tree for rendered aggregates of both existing and newly
registered documents. Mutable documents keep the aggregate check. Removing a protected path
or making its deletion policy mutable requires an explicit owner-reviewed
migration policy entry in the protected revision. Preserve pre-registration
guards until the corresponding document migrations land.

Before removing the Books lists, compare their active coverage to the new gate
on the same tree. Run the guard for a PR that changes only a non-curriculum
package. Reproduce refusal of a deleted or renamed history shard, a re-tracked
aggregate, an unauthorized policy change, and a missing or invalid inventory.
Verify that changing the candidate workflow or verifier cannot change the
required verdict. Check that a normal addition and an allowed mutable-owner
deletion pass. Record the trusted workflow revision, exact base, merge tree,
and required gate result in the PR evidence.

#### TypeScript package boundaries

Use the [VER37 package roles](VER37-contract-packages-shattering-test-kits-and-action-rebuilds.md#21-roles-and-names)
for the packages prepared for release. The TypeScript Warrant front end uses
a lexer and parser generated ahead of time from `warrant.tokens` and
`warrant.grammar`, with regeneration and parser agreement checked as specified
in [VER37 §11](VER37-contract-packages-shattering-test-kits-and-action-rebuilds.md#11-small-slices-in-order)
and the [VER04za proposal](https://github.com/adhithyan15/coding-adventures/blob/cf8fd18e3f56bb7b062ada4cb3ee9a15d477a411/code/specs/VER04za-warrant-generated-parsers.md).
Write the interfaces, factory ports, behavior and examples in Warrant. The
emitter generates a `*-contracts` package and `*-test-kit`, and can scaffold
the `*-implementation` package on explicit request. The authored
implementation exports its factory and receives collaborators through
contract types. A `*-composition` selects the concrete factories at its wiring
boundary, with justified implementation edges and tests against contract
doubles. The CLI entry point is part of the `doc-shard` composition. It supplies
the parser, document plans and scoped file access.

The [VER31d release proposal](https://github.com/adhithyan15/coding-adventures/blob/90ab854aad1aceb5d50e53f10d3086fc1eaab09a/code/specs/VER31d-typescript-contract-package-releases.md#6-order-of-work)
records `directed-graph` as the first pilot. Its generated contracts and test kit
come before the adjacency implementation. `state-machine` takes a graph
factory, and the `cli-builder` implementation takes graph and state-machine
collaborators through their contracts. The CLI Builder composition wires the
concrete factories. Reuse that wiring from the `doc-shard` composition under
VER37's rules for implementation edges. `test-bootstrap` retains its
`test-support` role.

The staged [graph test kit](https://github.com/adhithyan15/coding-adventures/tree/cf8fd18e3f56bb7b062ada4cb3ee9a15d477a411/code/packages/typescript/directed-graph-test-kit)
is a hand-written shatter shim that wraps the current graph implementation.
It provides experiments and regression cases for the pilot. The release
evidence must come from the contract-based package layout and its generated
test kit and conformance runs.

### 1b. Validate exhaustively, then publish through the release gate

The `doc-shard` CLI composition's source runtime closure includes the roles
selected for `cli-builder`, `directed-graph` and `state-machine`.
Publish the composition with that closure inlined under decision 7. Libraries
that use the parser depend on its contracts and receive it from a composer.
The destination also consumes `test-bootstrap` as a development dependency
at cutover. The tool names in this plan identify families. Record the exact
contracts, implementation and composition artifacts used by each release.

Nothing in this step is published until the package has met **all** of the
following. Each item is evidence committed in the package, not a statement in
a PR description.

**The VER31 floor (F1-F13), unchanged.** This is the existing release gate in
`.github/workflows/publish.yml`. It needs tests, coverage, lint, a recorded
security review whose scope the gate computes, fuzz and property suites on
every untrusted-input surface, benchmarks, README and CHANGELOG, zero runtime
dependencies, MIT licence, a reproducible assurance report, version rules,
OIDC trusted publishing with provenance, and independent capability
qualification. It also needs a hardware-key-signed tag and the owner's
approval of the `release` environment. Two floor checks block this plan
today:

- **F13 blocks every publication lane** until the VER35d independent
  capability qualifier is implemented (VER31 section 5). Until then, nothing
  in this step can be published, however good the evidence is. Phase 3
  waits for it.
- **F8 requires empty npm `dependencies`.** `doc-shard` and the paint chain
  depend on first-party siblings. Under decision 7, the source manifests
  keep those links and each published artifact ships with its closure inlined
  and an empty `dependencies`. Both releases require the gate changes in
  [Publishing with first-party dependencies inlined](#publishing-with-first-party-dependencies-inlined).

**What the destination consumes.** Inlining supplies the runtime dependency
closure for each composition. The destination needs these deliverables and
the contracts it imports directly:

- The `doc-shard` CLI composition, with its CLI Builder closure inlined.
- `paint-vm-svg`, with `pixel-container`, `paint-instructions` and `paint-vm`
  inlined. It re-exports the `paint-instructions` builders
  (`paintScene`, `paintRect`, `paintLine`, `paintPath`, `paintText` and the
  `PaintInstruction` type) from its inlined copy. Those, plus
  `renderToSvgString`, are everything `human-language-data` imports from the
  paint chain today (`src/figure.ts`), so the new repository depends on one
  paint package, not four.
- `test-bootstrap`, which is a development dependency only.

Every inlined package meets the release floor. The paint packages also meet
the paint-specific validation below. REPO01 requires releases for the packages
the destination consumes directly.

**Beyond the floor, for `doc-shard`.** It parses contributor-written Markdown
and turns headings into file names, so it is an untrusted-input surface that
writes files:

- *Corpus round trip.* For every document in `DOC_SHARD_PLANS` at the candidate
  commit, sharding then rendering reproduces the document byte for byte, and
  `--unshard` then `--shard` is the identity.
- *Differential.* While the old in-package copy still exists in the
  curriculum package, both copies produce identical output on every registered
  document and on the generated inputs below.
- *Property tests* over generated documents: headings at every level, fenced
  and indented code containing `#`, front matter, CRLF and mixed line
  endings, BOM, trailing whitespace and missing final newline, combining
  marks, right-to-left and wide characters, duplicate headings, and empty
  sections.
- *Fuzzing* of the parser and the heading-to-file-name function. Neither may
  crash. A generated name must never contain a path separator, `..`, a NUL,
  a Windows reserved name (`CON`, `NUL`, `COM1`...), or a trailing dot or
  space, and must never exceed the file-name length limit. Two headings must
  never map to names that collide on a case-insensitive file system.
- *Negative controls* for every check the CLI makes: a deleted shard, a
  repeated rank, a re-tracked aggregate, a stale aggregate, a wrong heading
  level, and a shard that does not start with its declared heading. Each
  must fail, and the test proves it does.
- *Capabilities* (CLAUDE.md rules 17-19). The library takes file access as an
  injected parameter. Only the CLI creates the real one, and it is scoped to
  the one document's file and its `.d/` directory, read and write. A test
  with a recording fake proves nothing outside that scope is touched. No
  network, no environment reads, no clock.
- *Platforms.* All of the above on Linux, macOS and Windows (`BUILD_windows`),
  since path and line-ending behaviour differ.
- *Coverage* at the library target of 95% line and branch, not just the 80%
  floor.
- *Use before release.* The package runs this repository's own shard checks
  in CI for at least four weeks, and across every PR that adds a shard in
  that time, with no fix to its behaviour. A fix restarts the clock.

**Beyond the floor, for the paint chain and `pixel-container`.** They
produce the book figures, so their output must be deterministic:

- Golden-file tests. Every figure the curriculum generates today renders to
  byte-identical SVG through the candidate package.
- Fuzzing of instruction streams into each VM: no crash, no unbounded memory
  or time, and well-formed output, or a typed error.
- SVG output escapes every text and attribute value. Check this with a
  property test, because the books embed it.
- The same coverage, platform, capability and use-before-release bars as
  `doc-shard`.

**`test-bootstrap`** is only a development dependency, so it never ships
inside another package. It is still published only through the same gate,
because the new repository's tests would run it.

#### Release checklist

Apply this checklist to each Phase 1b candidate. The package's committed
evidence and the trusted gate's `gate.json` are the records of its results.

1. **Verify the package boundaries.** Identify the Warrant contract, generated
   contracts and test kit, implementation factory, and composition entry point
   where applicable. Verify that the generated TypeScript front end accepts the
   candidate Warrant contract, then check generated-file drift, implementation
   conformance and composer integration. Verify that an implementation-only change reaches its
   implementation and composers, while a contract change reaches its contract
   consumers. Use the positive cases and negative controls in [VER37 §9.2](VER37-contract-packages-shattering-test-kits-and-action-rebuilds.md#92-acceptance-demonstrations).
2. **Identify what ships.** Record the source commit, package name and version,
   the build and test dependencies, and the runtime closure. Verify both the
   checkout manifest and the packed manifest and contents against F8 and F8b.
   Apply the inlining requirements to both `paint-vm-svg` and `doc-shard`.
   Verify that the packed `doc-shard` contains the qualified CLI Builder
   closure from the candidate commit. `test-bootstrap` is used for validation
   and is outside the shipped runtime closure.
3. **Generate and review the evidence.** Run the package BUILD and the Phase 1b
   checks above at the candidate revision. Run the generated test kit's unit
   cases and conformance suite, properties for contract claims, and fuzz cases
   for public input surfaces. Exercise the declared failures of every injected
   port and run SAT-backed checks for finite or bounded claims that fit the
   solver. Record the evidence by claim or operation, with seeds and budgets
   for generated runs, port coverage for faults, and CNF inputs and results
   for SAT. Record applicability by claim and port as specified in
   [VER31d §4.2](https://github.com/adhithyan15/coding-adventures/blob/90ab854aad1aceb5d50e53f10d3086fc1eaab09a/code/specs/VER31d-typescript-contract-package-releases.md#42-f2-and-f5-the-release-bar).
   Record platform and coverage
   results, the negative controls, and the CI runs that establish the
   use-before-release period where required. For `doc-shard`, that period starts
   when the extracted package runs the source repository's shard checks in CI
   and restarts after a behavior fix. Report the coverage thresholds actually
   achieved against the Phase 1b targets. Commit reproducible evidence,
   including the benchmark manifest, and obtain a `security-review.json`
   covering the bytes required by F4 after the evidence and package files are
   final. The current TypeScript workflow expects exactly one parent assurance
   report to declare the package as a live lane under VER31 §6.2. The VER31d
   proposal specifies the gate changes for TypeScript packages with their own
   Warrant evidence and assurance report.
4. **Exercise the packed package in a separate checkout.** Install the
   candidate tarball into a scratch consumer and run the public entry points
   used by `human-language-data`, `script-ductus`, and their build scripts.
   For `doc-shard`, run the library and the installed `doc-shard-cli` against
   the consumer's document plans and verify the scoped file binding uses the
   consumer checkout. Include a known-bad shard and confirm the check fails.
   Check argument compatibility for the existing scripts and CI calls, including
   the output of both `--list` modes and the usage-error exit status.
   The staged 0.1.0 tarball's bin target lacks a Node shebang. Running its
   target directly with Node reaches `defaultRepoRoot()`, which refuses
   `node_modules` installations. Verify both the bin and the consumer's root
   and plan selection before calling the npm candidate ready for the destination.
5. **Run the existing VER31 gate.** Use the [Publish workflow](../../.github/workflows/publish.yml)
   dry run with the package path and version on the candidate ref. Read the
   judge result and record any failed or `not-run` checks with their cause.
   A dry run produces diagnostic evidence. Publication requires a publishable
   decision on the tagged artifact, including independent F13 qualification
   under [VER35d](VER35d-required-capability-floor.md).
6. **Publish the judged artifact and verify adoption.** Follow [VER31 §9](VER31-tiered-release-standard.md#9-authorization-and-supply-chain)
   for the owner-signed `typescript/<dir>/v0.x.y` tag, artifact attestation and
   owner approval. For the first npm version, the owner verifies and uploads
   the exact judged tarball and registers the trusted publisher. Later releases
   use OIDC. Verify the published version and integrity against the judged
   artifact, then install the exact registry version in a clean consumer.
   At Phase 3, pin it with lockfile integrity and verify the destination's
   full build and books before cutover.

`tsconfig.base.json` is not a package. The new repository gets a copy at
cutover (open question 4).

### 1c. Move the shared test fonts

Move `NotoSansTamil-Static.ttf`, `NotoSansJP-Subset.ttf` and `OFL.txt` to a
neutral fixtures path (for example `code/fixtures/fonts/`), and update
`rust/font-subset`, `rust/pdf`, `rust/glyph-parser/tests/fixtures/oracle.txt`
and `code/scripts/generate_glyph_oracle.py`. The curriculum keeps its own
copies under `_fonts/`. Keep the font bytes identical so the glyph oracle does
not change. Only the path lines change.

Evidence: the three Rust crates' tests pass with the curriculum's `_fonts/`
directory absent from the checkout.

### 1d. Verification readiness plan

Keep this as a plan until the shared workflow is ready to use. Use
`directed-graph` to establish the release path for a leaf implementation and
`cli-builder` to exercise a composition with real dependencies. This checks
both cases before applying the workflow to the `doc-shard` CLI composition.
The original `doc-shard` extraction, the independent capability verifier, and
the book mirror can advance alongside the Warrant tooling.

At the baseline `2ccd41c7e6`, the graph, state-machine and CLI Builder Warrants
and test programs exist on `main`. The staged graph test kit provides a
hand-written prototype and regression cases. The existing Publish workflow
expects a parent report for TypeScript lanes and returns F13 `not-run` until
the independent qualifier is wired. Use those starting points for the work
below. Track open work and owners in GitHub Issues and link evidence from
the implementing PRs.

| Work | Prerequisites | Evidence that it is ready |
|---|---|---|
| Align the release specs | Review the staged VER04za, VER31d, VER31e and VER31f proposals against VER37, VER31 and VER35d | Land the decisions for the generated TypeScript front end, package roles, TypeScript report intake and coverage, first-party inlining, independent qualification, and publisher ownership. Identify the exact artifacts each pilot will release. |
| Generate the TypeScript Warrant front end | Adopt the grammar and admission rules for ports, factories, refinements, examples and claims | Ahead-of-time generation from `warrant.tokens` and `warrant.grammar` is reproducible. The TypeScript parser accepts the pilot contracts and agrees with the reference on supported corpus cases, diagnostic codes and budgets. Invalid syntax and a deliberately drifted generated file fail their checks. |
| Build the Warrant emitter and test kit | The generated front end parses and validates the contract surface | The emitter produces `*-contracts` and `*-test-kit` with a passing drift check. An explicit scaffold command creates a factory-shaped `*-implementation` package once. The kit runs examples and unit vectors, claim properties, fuzz cases and conformance. Connect injected-port faults and applicable SAT checks to the evidence, and demonstrate a deliberate defect is caught. |
| Qualify the first `directed-graph` implementation | Generated contracts and test kit, plus disposition of the open graph contract rows in VER31d §2 | The adjacency implementation exports its factory and passes the generated suite. Its BUILD reproduces per-file coverage, benchmarks, `assurance_report.json` and `ASSURANCE.md` at the candidate revision. Independent review covers the shipped source, build inputs and evidence. The implementation builds and tests in isolation with declared inputs. |
| Enforce the dependency boundaries in Kiln | A pilot implementation, a consumer, and a composer | The language pack reports declared edges and imported packages. The policy rejects a consumer importing an implementation. A contract change reaches its consumers, while an implementation-only change reaches its implementation, tests and composers. Exercise package-level selection first and the per-action behavior through Kiln as the corresponding VER37 slices land. |
| Wire independent TypeScript qualification | A real pilot candidate and the VER35d handoff | The trusted judge independently binds the declaration, source and exports, generated interfaces, shipped closure, static and runtime observations, Warrant evidence, and policy and artifact identities. The reference candidate qualifies, and missing, stale or mismatched evidence is refused. This work is tracked by [#21161](https://github.com/adhithyan15/coding-adventures/issues/21161). |
| Complete the npm artifact and publisher path | The adopted TypeScript gate, inlining rules, and qualified pilot | The judge checks reproducible evidence against the exact artifact, including the inlined closure when present. A malformed closure, an escaping import, or an artifact mismatch refuses release. The supported publishing route verifies the signed tag and attestation, exercises owner approval and isolated publisher authority, and installs the judged bytes in a clean consumer. The owner controls the first registry upload and trusted-publisher registration. |
| Repeat on the CLI chain | The pilot path and consumer dependency checks | Migrate `state-machine` to the graph contracts, then `cli-builder` to the graph and state-machine contracts and a composer. Run the release and clean-install checks on that composition. Then run the Phase 1b checklist on the doc-shard package roles and the `doc-shard-composition` artifact, including packed CLI invocation, checkout and plan selection, platform coverage, and the CI use-before-release period. Qualify `paint-vm-svg` and its closure and `test-bootstrap` for REPO01 cutover through the same gate. |

Use [VER37 §11](VER37-contract-packages-shattering-test-kits-and-action-rebuilds.md#11-small-slices-in-order)
and [VER31d §6](https://github.com/adhithyan15/coding-adventures/blob/90ab854aad1aceb5d50e53f10d3086fc1eaab09a/code/specs/VER31d-typescript-contract-package-releases.md#6-order-of-work)
to slice the implementation work. The inlining and release-routing designs
are staged in [VER31f](https://github.com/adhithyan15/coding-adventures/blob/22255ac5a15e0dda568b5aa9b6461e67e3215d9c/code/specs/VER31f-inlined-first-party-dependencies.md)
and [VER31e](https://github.com/adhithyan15/coding-adventures/blob/90ab854aad1aceb5d50e53f10d3086fc1eaab09a/code/specs/VER31e-per-package-release-repositories.md).

#### When to update `CLAUDE.md`

Update the standing instructions once the agreed tools and gate are on `main`
and the leaf and composition pilots have reproducible end-to-end evidence.
An engineer following the release checklist should be able to reproduce the
package evidence and judge result from a clean checkout, see the expected
refusals on deliberately invalid inputs, and verify the exact artifact in an
independent consumer. Record the source commit, build and judge run links,
artifact digest, published version and registry integrity when applicable,
and any owner-only release steps. Ask the owner to review the concise
instructions against those runs before adding them to `CLAUDE.md`. Keep
individual package and migration milestones in their specs and issues.

## Publishing with first-party dependencies inlined

This applies to every first-party package this repository publishes, not only
to this migration. It needs a VER31 / VER31a amendment and a change to
`code/scripts/release_gate.py` before Phase 1b can publish `doc-shard` and
`paint-vm-svg`. Land those as their own spec and PR. This section states the
requirements they must meet.

**In the tree.** A package may name a first-party sibling as a `file:`
dependency (or the lane's equivalent: a Cargo path dependency, and so on),
exactly as today. F8 on the tree changes from "no runtime dependencies" to
"no third-party runtime dependencies, and every first-party one is a source
dependency inside this repository, listed in
`code/assumptions/first-party-names.json`".

**In the artifact.** The pack step copies the built output of each package in
the first-party dependency closure, built from the **same tagged commit**,
into the artifact (for example under `inlined/<name>/`). It rewrites the
imports that point at those packages into relative paths. F8b is unchanged:
the shipped manifest's `dependencies`, `peerDependencies`,
`optionalDependencies` and `bundleDependencies` are empty. The registry
therefore never resolves a sibling by name.

**What the gate must add**, failing closed like the rest of VER31:

- *Inlining is reproducible.* The gate re-runs the inlining from the tagged
  tree and requires the inlined bytes to equal the artifact's, as F10 does
  for the assurance report. A hand-edited or stale inlined file is a refusal.
- *Inlining is recorded.* The artifact carries `inlined.json`: for each
  inlined package, its name, repository path, the tagged commit, and the
  SHA-256 of every inlined file. The gate checks it against what it rebuilt.
- *No residual reference.* After the rewrite, no shipped file imports or
  requires a first-party package by its registry name. A leftover bare
  import would make npm fetch the sibling at install time and reopen the
  path this design closes. This is a scan of the artifact, with a negative
  control that plants such an import.
- *Each inlined package meets the floor itself.* Its tests, coverage, lint,
  fuzz and property suites (F1-F3, F5) pass at the tagged commit, and it has
  the Phase 1b validation evidence. Inlining a package that could not be
  released on its own is a refusal.
- *Review covers what ships.* F4 already requires the security review to
  cover every file in the built artifact, so inlined code is reviewed as part
  of the package that ships it. No change is needed, but the falsification
  tests must include an inlined file missing from the review scope.
- *Disclosure names the closure.* VER31a section 2.4 already requires the
  disclosure to name the first-party dependency closure and each member's
  tier. With inlining, it also says the members are inlined, at which commit.

**What this buys.** A published package fetches nothing else from the
registry. A later malicious or broken release of `paint-instructions` cannot
reach anyone who installed `paint-vm-svg`, because `paint-vm-svg` does not ask
the registry for it. A fix to an inlined sibling reaches consumers only through
a new release of each package that inlines it, and each of those passes its
own gate. Consequences:

- The same code ships more than once. Two packages that inline
  `paint-instructions` each carry their own copy.
- A consumer that installs two such packages gets two separate module
  instances. Inlined code must therefore not rely on identity across package
  boundaries: no `instanceof` on another package's classes, no shared
  module-level singletons or registries, and no `unique symbol` or
  `WeakMap` keys passed between packages. The paint chain passes plain data
  today (`paint-instructions` documents that it routes "without instanceof
  checks"). A test must keep it that way: render a scene built with one
  inlined copy through another package's copy.
- A security fix in a widely inlined package means re-releasing every package
  that inlines it. The gate's `inlined.json` makes the list computable. A
  script that lists the dependents of a given package and commit belongs with
  the gate change.

## Phase 2: create the new repository as a read-only copy

The owner creates the repository. Name to be decided (open question 1). Make
it public once open question 2 is settled.

### Staged imports

The import is staged, smallest and safest first, rather than done in one pass.
Each stage re-runs `git filter-repo` from a full clone of this repository's
`main` with a wider path set, and replaces `upstream` with the result. Commits
already imported keep their content, but their IDs change when the path set
widens, so `main` in the new repository is rebuilt on top of each new
`upstream`, not merged.

| Stage | Paths | Status |
|---|---|---|
| 1. TeX sources | `code/learning/human-languages/*.tex` (every `.tex` file has only ever lived there) | Done 2026-12-26: 12,452 files, 1,290 commits, tree identical to `main` at `2dbdc523d6`. Does not compile. |
| 2. What the books need to compile | the rest of `code/learning/human-languages/` (fonts, figures, `_shared/`, data), the book scripts, `human-language-data`, `script-ductus`, and the sibling packages | Done 2026-12-26: 315,614 files, 2,305 commits, tree identical to `main` at `2dbdc523d6`. All 23 books compile there under `check-book-compile.sh --strict`. |
| 3. Everything else in "Moves to the new repository" | specs, lessons, `language-ladder` (with its history as `script-writing-visualizer`), `retire-language-ladder.yml` | Done 2026-12-26: 316,208 files, 2,367 commits, tree identical to `main` at `1e4dc8a153`. Nothing the books compile from changed since stage 2. |

Decisions made at stage 1 that later stages keep:

- **Message rewriting.** `#N` becomes `coding-adventures#N`. This keeps the
  reference readable without linking it, because an `owner/repo#N` link
  would add a cross-reference to about 1,300 pull requests here.
- **Provenance trailer.** Every commit gets an `Upstream-Commit: <sha>`
  trailer, appended to an existing trailer block when there is one, so
  `Co-Authored-By` lines stay trailers.
- **Workflows stay inactive.** Workflows are imported under
  `.github/workflows-upstream/`, not `.github/workflows/`, so nothing runs or
  publishes in the new repository until it is ported deliberately.
- **Verification.** `git ls-tree -r` of the imported paths at both `main`s
  must be identical (paths, modes and blob IDs).

Found at stage 2:

- **The books need Ubuntu 26.04 with TeX Live 2025.** That is what CI's
  `ubuntu-latest` runs. TeX Live 2023, on Ubuntu 24.04, fails in fontspec on
  the books' font set-up (`The font "lmmonolt10-bold.otf" cannot be found`).
  When the books workflow is ported (Phase 2), it must not pin an older
  runner image.
- **The compile sandbox needs user namespaces.** `book_native_sandbox.py`
  runs XeLaTeX and rsvg-convert inside bubblewrap with a fresh `/proc`. A
  `chroot` cannot do that. A runner, or a local root for another Ubuntu
  release, must be entered in a way that keeps user namespaces and the real
  `/proc` visible.
- **Stage 2 also copies the sibling packages and `tsconfig.base.json`.**
  `human-language-data` builds against `test-bootstrap`, `pixel-container`,
  `paint-instructions`, `paint-vm` and `paint-vm-svg` through `file:`
  dependencies. They are copies, not the published packages Phase 1b
  validates, and are replaced by those packages before cutover.

Found at stage 3:

- **`language-ladder` was renamed.** It was `script-writing-visualizer`
  until coding-adventures#8882, so stage 3 imports both paths. The rename
  check (`git log -M --diff-filter=R` over the whole history, with
  `diff.renameLimit` raised so detection is exhaustive) found no other
  imported path with an earlier name.
- **Lessons are chosen by subject, not by keyword.** 206 lessons mention the
  curriculum; the 125 imported are those only about it. The other 81 teach
  something general and stay here (see "Stays here"). No lesson added after
  the list was made is curriculum-only.

### Initial import, with history

Run once, locally, on a full (not shallow) clone of this repository:

1. List every path the curriculum has ever lived at. Run `git filter-repo
   --analyze` and check `renames.txt` for older names of the directories
   above, so history before a move is not cut off.
2. `git filter-repo` with one `--path` for each item in "Moves to the new
   repository" and each older name found in step 1, **plus** the packages it
   currently links to (`test-bootstrap`, `pixel-container`,
   `paint-instructions`, `paint-vm`, `paint-vm-svg`, `doc-shard`, `cli-builder`,
   `directed-graph`, `state-machine`, and `tsconfig.base.json` as those paths
   enter the source dependency closure). Keep every path identical to this
   repository.
   Hard-coded paths in tests, scripts and workflows then keep working
   unchanged during the copy phase.
3. Push the result to the new repository's `upstream` branch.

Including the sibling packages is temporary. It lets the copy build with its
existing `file:` links and no edits. These copies are **not a release**. The
content is already public in this repository, and the copy only mirrors it.
In the new repository each copied package is marked `"private": true` in an
overlay, the new repository has no publish workflow, and nothing consumes the
copies from outside. They are replaced by published versions in Phase 3, and
only once Phase 1b has published them.

### Keeping it in sync

- `upstream` holds only commits replayed from here. Nobody commits to it by
  hand.
- `main` = `upstream` + a small, declared set of overlay files the new
  repository needs that this one does not: its own `README.md`, `LICENSE`
  and `LICENSING.md`, its workflows (copied from here, triggers adjusted),
  its Pages configuration, and a `SYNC.md` that says the repository is a
  read-only copy and where to send changes.
- A scheduled workflow in the **new** repository pulls from this public
  repository. Nothing here holds a token for the new repository:
  1. Fetch this repository's `main` with `--filter=blob:none`.
  2. Replay new commits that touch the mirrored paths onto `upstream` with
     `git format-patch <last>..<head> -- <paths>` and `git am`. That keeps
     authors, dates and messages. `main` here is squash-merged, so history is
     linear. Each replayed commit gets an `Upstream-Commit: <sha>` trailer.
  3. Merge `upstream` into `main`.
- **Fidelity check.** After every sync, compare tree object IDs. For each
  mirrored path, `git rev-parse <here>:<path>` must equal `git rev-parse
  upstream:<path>`. Equal tree IDs prove the content is byte-identical. A
  mismatch fails the sync and does not push.
- **Read-only check.** A required check on the new repository's `main` fails
  if any file outside the overlay list differs from `upstream`. Pull requests
  to mirrored paths are closed with a pointer to this repository.

### Building and publishing on its own

- Port the three book and data workflows. Keep their action pins and
  hardening (`check_books_action_pins.py`, the publication preflight, the
  rules that came out of the RCE write-up). Re-check every
  `pull_request_target` or fork-reachable path for a public repository.
- Enable GitHub Pages on the new repository. The workflow publishes the
  catalog (`index.html`, `catalog.json`, PDFs, curriculum-gaps and LaTeX
  warning reports) to its site root, and creates book Releases there. During
  the copy phase, publish to a staging path or don't create Releases, so
  that two repositories don't both claim the same release.

Evidence for Phase 2:

- Two consecutive scheduled syncs pass the fidelity check, one of them after
  a real curriculum commit landed here.
- The new repository's book workflow compiles every registered book, and its
  Pages site serves a catalog. Compare the catalog with this repository's
  `/human-languages/books/catalog.json`: the same books, and PDFs of
  comparable size. LaTeX output is not byte-reproducible, so compare page
  counts, not hashes.
- `human-language-data` and `script-ductus` full test suites pass in the
  new repository on Linux and macOS.

## Phase 3: cutover

Short and coordinated, ideally on one day.

1. **Freeze here.** Announce it, and stop merging curriculum PRs here. Close
   or retarget any that are open.
2. **Final sync** and fidelity check.
3. **Switch to published packages.** Precondition: every package in
   Phase 1b is published through the gate. If any is not, cutover waits. In
   the new repository, delete the copied sibling packages and depend on the
   exact npm versions of the Phase 1b deliverables and any contracts it
   imports, pinned in the lockfile with integrity hashes. `test-bootstrap`
   remains a development dependency. `human-language-data` imports the paint
   builders from `paint-vm-svg`'s re-exports. Its CI must pass on the published
   versions, and every book must build, before the next step. Then remove
   `SYNC.md`, the read-only check and the sync workflow. The new repository
   now accepts changes. Add its own branch protection and
   required check (its `Human Languages Books gate`).
4. **Make it the publisher.** Turn on Releases and the site-root Pages
   publish in the new repository. Turn off the `publish` job of
   `human-languages-books.yml` here, in a one-line PR.
5. **Redirect.** Replace `/human-languages/books/` on this repository's Pages
   site with a redirect page (a `meta refresh` plus a visible link, which
   works on GitHub Pages without server configuration). Keep the route in
   `preserved-routes.txt`. Update `README.md`, `code/learning/README.md`,
   `LICENSING.md`, the landing page and `human-language-books.product` to
   link to the new site and repository. The product page's evidence paths
   must point at the new repository, or be removed, so `claims.ts` does not
   cite files that no longer exist.
6. **Transfer issues** about the curriculum to the new repository.

Evidence: the old URL lands on the new catalog on a 320 px viewport and on
desktop (PF02); a new curriculum PR in the new repository builds and merges
there.

## Phase 4: delete here

One pull request, because removing the corpus without its checks, or the
checks without the corpus, leaves `main` red in between.

Delete:

- Every path in "Moves to the new repository" except lessons (below).
- `.github/workflows/human-languages-books.yml`,
  `human-languages-books-macos.yml`, `human-language-data-macos-full.yml`,
  `retire-language-ladder.yml` (its one-off job already ran).
- The curriculum entries in `DOC_SHARD_PLANS` (eight) and the matching guard
  globs and `.gitignore` lines.
- `ci.yml`: `LEAN_SPARSE_PATTERNS` and every use of it; the
  `run_human_language_corpus` output; the mojibake step for the corpus; the
  `test_human_language_hot_files.py` line; the curriculum lines in the
  `consumer-validation` sparse list. Every job then does a plain checkout.
  Measure checkout time before and after.
- `ci-gates.json` gate `human-language-corpus`, and its section in
  `ci-gate-registry.md`; the sparse-expression generator in
  `ocaml_toolchain_lock.py`.
- The build-tool boundary entry and fixture cases listed in the coupling
  table, then run `sync-boundary` and regenerate the Swift and C# copies;
  the Go `cigates_test.go` cases that use curriculum paths (replace them with
  neutral paths, so the gate logic keeps its coverage); the Go
  `build_front_invocations_test.go` comment; `products_docs_input.go`.
- The data-registry entries listed in the coupling table. For the
  monkey-patching allowlist, removing entries only lowers the ratchet.
- `.gitattributes` and `.gitignore` lines; `.claude/hl-loop-state.json`.

Lessons: remove the ones whose subject is only the curriculum or the books (a
triage list goes in the PR description). Keep every lesson whose rule applies
elsewhere, even if a curriculum PR taught it. Spot-check categories "Testing &
coverage" and "CI & GitHub Actions", which hold most of the mentions.

Specs: the curriculum specs moved in Phase 2. Leave `REPO01` (this file) as
the pointer to where they went.

Before merging, the owner removes `Human Languages Books gate` from main's
required status checks. Do it only once everything else in the PR is green,
so the window without the check is minutes.

Evidence:

- `rg -l 'human-languages|human-language-data|script-ductus|language-ladder'`
  outside CHANGELOG.d shards, dated audits, the blog post and this spec
  returns nothing.
- A full build (`build-tool --force`) and the full contracts job pass.
- Checkout time for a typical job, before and after.

## Risks

- **Clone size does not shrink for full clones.** Git history still holds
  the corpus blobs. Shallow and partial clones, which is what CI and most
  agents use, get the benefit immediately. Shrinking full clones would need
  a history rewrite of a public repository with about 22,000 merged PRs. That
  breaks every open PR, fork and local clone, so this plan does not do it.
- **The required-check gap.** Covered in Phase 4. If a merge is blocked,
  the owner can re-add the check, and nothing else needs undoing.
- **Two publishers during the copy phase.** Covered in Phase 2: the copy
  publishes to staging only.
- **The sync job can drift silently.** The tree-ID fidelity check fails
  closed instead.
- **Cutover may wait a long time.** F13 blocks every publish until VER35d
  is implemented, and the use-before-release clock is at least four weeks.
  That is acceptable by design. The read-only copy can run as long as
  needed, and nothing here is deleted while it does.
- **Shared packages change after the split.** The new repository pins npm
  versions. A breaking change here reaches it only when it upgrades.
  `paint-*` changes now need a release to reach the books.
- **Rollback.** Before Phase 4, nothing here has changed except the Phase 1
  extractions, which are improvements on their own. After Phase 4, reverting
  the deletion PR restores everything, because history keeps it.

## Open questions

1. The new repository's name. Suggested: `human-languages`.
2. Before it goes public, review `_assets/LICENSE.md` and the provenance
   records for third-party data (dictionary extracts), to confirm each
   upstream licence allows redistribution there. `LICENSING.md` already
   says the authored prose is CC BY-SA 4.0 and the code is MIT.
3. Should the retired `language-ladder` app move at all? It is no longer
   deployed. Moving it keeps its history next to the data. Leaving it out
   makes the new repository smaller. Recommendation: move it, and delete it
   there later if it is not revived.
   Copied at stage 3 on that recommendation. It can still be deleted there.
4. Should `tsconfig.base.json` be copied into the new repository
   (recommended) or published?
5. ~~F8 and first-party dependencies.~~ Decided: inline at publish time
   (decision 7). What is still open is only how: the VER31 / VER31a amendment
   and the `release_gate.py` change, as their own spec and PR.
