# REPO01: Move the human-languages curriculum into its own repository

## Status

Plan only. Nothing in this document is implemented. Each phase below lands as
its own pull request (or, for Phase 2, its own repository), and each says what
it must show before the next one starts. A phase that has not shown its
evidence has not passed.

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
| `doc-shard-cli` and its library | Repository-wide infrastructure: 120 of the 171 documents in `DOC_SHARD_PLANS` are outside the curriculum (34 of 42 when this was written; the table grew to 171 by 1a), and CLAUDE.md rule 12 tells every contributor to use it. Becomes its own package (Phase 1a). |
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
| The curriculum depends on sibling packages through `file:` links | `human-language-data` and `script-ductus` BUILD files install `test-bootstrap`, `pixel-container`, `paint-instructions`, `paint-vm`, `paint-vm-svg`; `tsconfig.json` extends `../tsconfig.base.json` | Phase 1b publishes them; Phase 3 switches the new repository to the published versions |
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
| 1d. VER31 / VER31a amendment and `release_gate.py` support for inlining | Phase 0 merged | 1a, 1b, 1c, 2 |
| 2. Read-only copy | the owner has created the repository | 1a, 1b, 1c |
| 3. Cutover | 1d is merged, **every** package in 1b is published, and Phase 2's evidence holds | |
| 4. Delete here | Phase 3 done | |

Phase 2 can start early and run for a long time. Phase 3 is the only step that
depends on anything being published, and it does not start until 1b has
finished for every package.

## Phase 0: this spec

Commit this document. No other change.

## Phase 1: untangle the shared pieces here

Three independent pull requests. None of them moves curriculum content. The
curriculum keeps working here throughout.

### 1a. `doc-shard` becomes its own package

1a is a move, not a copy. Two copies of `DOC_SHARD_PLANS` would drift,
because new packages register their changelogs in it often, and a
differential test between two drifting lists measures the drift, not the
code. So the old copy is deleted in the same pull request that creates the
package, and the comparison between old and new is made once, in that pull
request, on every registered document (see Evidence).

It lands as two pull requests.

**1a-i. Create the package and switch every caller to it.**

- Create `code/packages/typescript/doc-shard/`, package
  `@coding-adventures/doc-shard`, with `BUILD`, `BUILD_windows`,
  `README.md`, sharded `CHANGELOG.d/` and `required_capabilities.json`. Bring
  `doc-shard.ts`, `doc-shard-cli.ts`, `doc-shard-legacy.ts`,
  `DOC_SHARD_PLANS`, the backlog-id helpers, and the two helpers they use
  from `constants.ts` (`reportableFilename`, `stripControlCharacters`) and
  `manifest-path.ts` (`assertRelativeManifestPath`). The curriculum keeps its
  own copies of those helpers, which its other code uses.
- **File access is injected** (CLAUDE.md rules 16-19). The library takes a
  `DocShardFiles` port as a parameter and never imports `node:fs`. The port
  is a hand-written interim bridge, because the TypeScript capability
  generator (D21a) does not yet emit write, list, create or delete
  interfaces. Each method names the D21 `fs` action it maps to, and the ones
  with no action (no-follow `lstat`, `realpath`, exclusive create) are
  recorded as generation gaps, as `forme-deploy-runner-fs-adapter` does. The
  only module that imports `node:fs` is `src/node-files.ts`, exported as the
  `./node` subpath. The CLI is the application boundary that passes it in.
  Standard streams and `process.argv` are also passed in, so the CLI
  function itself is testable without touching the process.
- **Tests use `@coding-adventures/test-bootstrap`**, not vitest: no new
  manifest may declare vitest (`vitest_legacy_policy.py`). The existing
  `doc-shard.test.ts` and its CLI tests move with the code. They bind the
  real port once at the top of the file, and a recording fake port checks
  that nothing outside the document's own path and `.d/` directory is
  touched. The monkey-patching allowlist entry for the old test file is
  removed, and the new file has no findings.
- `human-language-data` depends on `doc-shard` through `file:`. Its
  `src/doc-shard-cli.ts` becomes a thin wrapper that keeps the three names
  its corpus tests import (`DOC_SHARD_PLANS`, `defaultRepoRoot`,
  `unshardDocContents(root, plan)`) and binds the real port. Its
  `shard:docs`, `unshard:docs`, `check:doc-shards` and `backlog:id` scripts
  run the new package's CLI. `script-ductus`'s scripts, `ci.yml` "Verify
  sharded documents rebuild", `verify-human-languages.sh` and the
  `.gitignore` comment point at the new package.
- The package registers itself with the repository: build-tool
  `sync-boundary`, the TypeScript portability census, and the
  `human-language-corpus` gate in `ci-gates.json` (its tests read the
  curriculum's 51 registered documents).

**1a-ii. Move the guards.** Move the `doc_shard_globs` and
`tracked_doc_monoliths` guards out of the books workflow into an ungated job
in `ci.yml`. `doc-shard.test.ts` keeps pinning both lists against
`DOC_SHARD_PLANS`, now at their new location. Update CLAUDE.md rule 12 and
add one lesson recording the move.

Evidence:

- 1a-i: for every registered document, the old and new CLIs give identical
  `--check` results and identical `--unshard` output, byte for byte, and
  `--shard` writes the same files. The comparison is run against the
  pre-move commit and recorded in the pull request.
- 1a-i: the package's own tests pass on Linux, macOS and Windows, and the
  shard check passes from the new package in CI.
- 1a-ii: deleting one shard of a non-curriculum document fails the moved
  guard (negative control), and a PR that touches no curriculum path still
  runs the guard.

**Found at 1a-i.** The old-vs-new comparison ran against the pre-move CLI
built from `human-language-data` at `1e4dc8a153`, placed at the same depth so
it found the same repository root. All 195 cases matched in exit code,
standard output and error message (stack frames differ only in file paths and
line numbers):

- `--check` of everything and of each of the 171 documents, an unregistered
  path, a `../` path, no arguments and an unknown flag.
- `--unshard` of each document: the same 171 files, byte for byte.
- `--shard` of each rendered document: the same outcome and the same
  resulting `.d/` tree (by a digest over names and bytes) for all 171.
- `--backlog-id` for five subjects, including an empty one and a non-ASCII
  one.
- Twelve faults injected into the checkout: a stale rendered view, a
  malformed name, a wrong digest, a second section in one shard, a
  symbolically linked shard, a `.d/` that is itself a link, a missing
  `_meta.md`, an empty shard, a non-Markdown file, a wrong backlog id, a
  repeated rank and a subdirectory.

What it showed beyond equality, all of it true of the old code too:

- `--unshard` then `--shard` is not the identity for 90 of the 171
  documents. A fresh shard numbers entries in steps of ten, so hand-picked
  ranks are renamed. No shard body changes, and every one of the 90 renders
  back to the same bytes. 78 are an exact identity, and the 3 with
  grandfathered legacy fragments refuse to reshard, by design.
- A subdirectory inside a `.d/` is ignored silently; `--check` exits 0. A
  stray non-Markdown file is reported. 1b decides whether a subdirectory
  should be refused too.
- A repeated rank passes, and should: two branches may add the same rank,
  and the slug and digest keep the names distinct.
- Malformed shards are reported by an uncaught exception, with Node's source
  excerpt and stack, not a one-line message. The exit code (1) is right. 1b
  should make the CLI print the message alone.

**Done at 1a-ii.** Rather than moving the two hand-kept lists, the guard step
in `ci.yml`'s contracts job (no `if:`) reads them from
`doc-shard-cli --list append-only-globs` and `--list render-targets`, which
derive them from `DOC_SHARD_PLANS`. Before the books workflow's copies were
deleted, the derived lists were compared with them: identical, 147 globs and
171 paths. Exercised with git plumbing, without touching the working tree:
a clean pull request passes; one deleting an append-only shard fails and names
it; one deleting a mutable planning owner passes, as it should; a tracked root
`CHANGELOG.md` fails; and an empty list fails instead of passing vacuously.
Moving the guard also showed that three registered documents had no
`.gitignore` line (`storage-leveldb-read-write`, `storage-lsm-run-store`,
`dom-core`). They have one now, and every plan is pinned with
`git check-ignore`. CLAUDE.md rule 12 names the package. One lesson records
why the lists are generated.

### 1b. Validate exhaustively, then publish through the release gate

Candidates, in dependency order: `test-bootstrap` (development dependency
only), `pixel-container`, `paint-instructions`, `paint-vm`, `paint-vm-svg`,
`doc-shard`. None of them is on npm today, and none has a
`security-review.json`.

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
- **F8 requires empty npm `dependencies`.** `paint-instructions` (1),
  `paint-vm` (1) and `paint-vm-svg` (2) depend on their first-party siblings.
  Under decision 7 that stays true in the tree, and the **artifact** ships
  with those siblings inlined and an empty `dependencies`. The gate does not
  support this yet. "Publishing with first-party dependencies inlined"
  below says what must change. `doc-shard` imports only Node built-ins, so
  this does not affect it.

**What gets published.** Under decision 7 a package's first-party
dependencies ship inside it, so only packages that someone consumes directly
need a release:

- `doc-shard`.
- `paint-vm-svg`, with `pixel-container`, `paint-instructions` and `paint-vm`
  inlined. It re-exports the `paint-instructions` builders
  (`paintScene`, `paintRect`, `paintLine`, `paintPath`, `paintText` and the
  `PaintInstruction` type) from its inlined copy. Those, plus
  `renderToSvgString`, are everything `human-language-data` imports from the
  paint chain today (`src/figure.ts`), so the new repository depends on one
  paint package, not four.
- `test-bootstrap`, which is a development dependency only.

`pixel-container`, `paint-instructions` and `paint-vm` are still validated to
the full bar below, because their code ships inside `paint-vm-svg`. They are
just not released on their own unless someone needs them directly.

**Beyond the floor, for `doc-shard`.** It parses contributor-written Markdown
and turns headings into file names, so it is an untrusted-input surface that
writes files:

- *Corpus round trip.* For every document in `DOC_SHARD_PLANS` (171 at 1a),
  sharding then rendering reproduces the document byte for byte, and
  `--unshard` then `--shard` keeps every shard body and renders back to the
  same bytes (it may rename hand-picked ranks; see "Found at 1a-i").
- *Differential.* The old in-package copy is deleted at 1a-i, so this is the
  one-time comparison made there on every registered document, repeated for
  the generated inputs below against the pre-move commit's code.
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
  malformed or misdigested name, a re-tracked aggregate, a stale aggregate, a wrong heading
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

**Done at 1b, for the paint chain and `pixel-container`.** Evidence is in
each package's tests and `CHANGELOG.d`:

- *Golden figures*: all 1,181 committed book figures render byte-identically
  through the changed chain (`human-language-data`'s `check:figures`). A
  one-byte change to one figure makes it fail (negative control). The
  release-time form of this check, run against the packed candidate artifact
  rather than the tree, waits for 1d.
- *Fuzzing and properties* (seeded, each in `tests/properties.test.ts`),
  judged where output is XML by a strict XML 1.0 parser written for the
  purpose and itself tested with 14 negative controls:
  - `paint-vm-svg`:
    - 3,000 typed scenes render well-formed or are refused deliberately,
      with output bounded by input size;
    - over 6,000 scenes, every `filter` and `clip-path` is one `url(#id)`
      that resolves to the right kind of definition, defined once;
    - 3,000 corrupted scenes never yield malformed output;
    - 3,000 caller strings round-trip exactly.
  - `paint-vm`:
    - routing in painter's order over 2,000 scenes;
    - an exact nesting limit;
    - an exact work limit, including 60 levels of shared children (2^60
      leaves) refused after 2^20 dispatches, and size charged as well as
      count (shared 1000-command paths are refused);
    - `deepEqual` and `patch()` bounded, equal values included;
    - `patch()` deletions and insertions over 2,000 pairs.
  - `pixel-container`:
    - 5,000 round trips;
    - 5,000 invalid coordinates and capped sides;
    - 3,000 writes that each touch exactly four bytes.
  - `paint-instructions`: own fields win over options in all eleven
    builders.
- *Found and fixed*:
  - Unbounded nesting and self-containing scenes overflowed the stack. The VM
    now refuses them with `NestingTooDeepError`.
  - Total work was unbounded for scenes that share children. Renders,
    `deepEqual` and `patch()` now have budgets that count size as well as
    instructions, enforced by `SceneTooLargeError`.
  - Layer, clip and gradient ids could break out of `url(...)`, or collide
    with each other or with generated ids. They must now be plain names,
    unique within one SVG.
  - Characters XML cannot carry made the SVG malformed. They are now refused
    by field and code point.
  - Forbidden glyph references are no longer written.
  - Tab, newline and carriage return did not round-trip.
  - Path coordinates were not checked for finiteness.
  - Fractional and `NaN` pixel coordinates read across two pixels.
  - Pixel dimensions were unchecked, with no allocation cap and no cap on
    either side.
  - Options could override a builder's `kind`.
  - The SVG README wrongly said `http:` images were allowed.
- *Escaping property*: done (the round-trip test above).
- *Coverage*:

  | package | tests | lines | branches |
  |---|---|---|---|
  | `paint-vm-svg` | 125 | 100% | 99.15% (was 90.76%) |
  | `paint-vm` | 64 | 100% | 99.15% |
  | `pixel-container` | 32 | 100% | 100% |
  | `paint-instructions` | 69 | 100% | 100% |
- *Dependents*: every library that depends on `pixel-container` still
  passes its own suite: the image transforms, point operations, four codecs,
  `path-raster`, and `diagram-to-paint`. The canvas and ASCII backends pass
  against the changed VM. The three programs that depend on `pixel-container`
  were not run.
- *Security review*: rounds 1 and 2 passed. Their seven LOW findings are
  fixed above, each with a negative control. The canvas backend does not
  yet charge its instructions' sizes; it bounds instruction count only.
- *Still open*:
  - the macOS and Windows runs;
  - capability declarations (`pixel-container` has no
    `required_capabilities.json` yet);
  - the four weeks of use;
  - the artifact-level golden check.

**`test-bootstrap`** is only a development dependency, so it never ships
inside another package. It is still published only through the same gate,
because the new repository's tests would run it.

When a package has met all of this, release it under VER31: signed tag
`typescript/<dir>/v0.x.y`, gate, attestation, owner approval. Per section
9.3, the owner publishes the first version of each package by hand from the
gated, attested artifact, and registers the trusted publisher. Later versions
go through OIDC.

Evidence: for each package, the gate's `ASSURANCE.md` shows every floor check
passing; `npm view @coding-adventures/<name>` shows the version with
provenance; and a scratch project outside this repository installs it and
runs it.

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

## Publishing with first-party dependencies inlined

This applies to every first-party package this repository publishes, not only
to this migration. It needs a VER31 / VER31a amendment and a change to
`code/scripts/release_gate.py` (Phase 1b cannot publish the paint chain
without them). Land those as their own spec and PR. This section states the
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
   `paint-instructions`, `paint-vm`, `paint-vm-svg`, `doc-shard`,
   `tsconfig.base.json`). Keep every path identical to this repository.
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
   exact npm versions from Phase 1b (`doc-shard`, `paint-vm-svg`, and
   `test-bootstrap` as a development dependency), pinned in the lockfile
   with integrity hashes. `human-language-data` imports the paint builders
   from `paint-vm-svg`'s re-exports. Its CI must pass on the published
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
- The curriculum entries in `DOC_SHARD_PLANS` (51 at 1a: the 48 under
  `code/learning/human-languages/` plus the `human-language-data`,
  `script-ductus` and `language-ladder` changelogs) and the matching guard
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
