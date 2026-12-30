# CI Gate Registry — v1

## Overview

The **CI gate registry** is a checked-in, declarative description of which
GitHub Actions jobs a change actually needs. The build tool evaluates it during
the planning pass and emits one boolean per gated job, which
`.github/workflows/ci.yml` consumes as a job-level `if:` condition.

Its one job is to answer, per pull request: *does this change require this
check?* A Ruby compiled-grammar regeneration pipeline has nothing to say about a
human-languages curriculum PR, and should not run on one.

## Motivation

Before this registry, `ci.yml` carried eleven "always-on contract consumer"
jobs. None of them declared `needs:`, so they were scheduled *ahead of* the
`detect` job — the job whose entire purpose is to work out what needs to run.

Measured across 35 successful pull-request runs (2026-09-01):

| Quantity | Value |
| --- | --- |
| Mean wall-clock per run | ~91 min |
| Total execution across all 16 jobs | ~48 min |
| `detect` queue time before starting | 43 min (median) |
| `build` execution | 8.1 min median, 17 min p90 |

About **70% of pull-request wall-clock was queueing, not compute**. Each run
claimed 16 concurrent runner slots against a saturated account-wide ceiling, so
every unnecessary job lengthened the queue for every other run in flight. The
cheapest available speedup was therefore not to make jobs faster, but to stop
starting the ones a change does not need.

This is the same principle already recorded in `lessons.md`: *"intensive checks
belong on main, not PRs — fast PR iteration matters more than 100% per-PR
coverage."* The registry generalizes it from a case-by-case judgment into
something the planner enforces.

### Neutral geometry fixtures

The process-free `geometry2d-v1` and `bezier2d-flattening-v1` validators
and their focused unit tests run in the metadata step. A fixture-only
change selects that job even when it maps to no native package. Native
fixture readers and their build-plan scheduling are separate conformance
owners. The neutral check establishes the shared inputs' validity.

## Incremental metadata checks and daily reconciliation

The daily 00:00 UTC CI run on `main` MUST reconcile the complete metadata
inventory. Manual dispatch and a forced full PR build also select the
contracts job. The other scheduled runs still build the full package
matrix, including package-owned checks.

For incremental PRs and pushes, plan against the checked-out tree using
the PR base SHA or the existing main push catch-up base. A change that
only adds or edits top-level prose specifications may skip the contracts
job. Workflow and checker changes, machine data, removals, type changes
and renames all select it.
Specifications read by metadata validators, including assumption and
release ledgers, Windows/toolchain policy and workflow contract specs,
are metadata inputs. Declare those document paths in the selector. If
the change set cannot be classified, run the full job.

The benchmark content guard checks the changed files on incremental runs,
including on the lightweight prose path. A policy input change or an
unreliable changed-file scope selects the full scan. Reconciliation also
runs the full scan. The required CI gate checks that the contracts
job result matches a valid selector, including when it was skipped.
For selected runs keep the full commit/tree history and working tree
with `fetch-depth: 0` and `filter: blob:none`. Barcode evidence and
dependency policies continue to use the available historical objects
and baseline refs. The reconciliation run checks every Cargo root.

The TF01 bootstrap harness and fuzz-v1 validators and their focused
tests are owned by the Python test-bootstrap package. Both build fronts
run them. A change to either corpus, the validators or their tests, or
their shared TFV helper must select that package. The daily full package
build runs the same checks. Preserve the selection of the other language
consumers of these inputs.

## Registry file

`code/specs/data/ci-gates.json`.

JSON, not YAML: the build-tool Go module has zero third-party dependencies and
no `go.sum`, and JSON is already the grain of every other machine-read artifact
in the repo (`build-plan.json`, `.build-cache.json`, the conformance corpus).

```json
{
  "schema_version": 1,
  "gates": {
    "<job-id>": {
      "description": "One line: what this job proves.",
      "packages": ["<language>/<name>", "<language>/programs/<name>"],
      "paths": ["code/fixtures/example/**", "code/scripts/example.py"]
    }
  }
}
```

- `<job-id>` MUST be the literal job key in `.github/workflows/ci.yml`.
- `packages` are qualified package names in the build tool's convention:
  `code/packages/<lang>/<dir>` becomes `<lang>/<dir>`, and
  `code/programs/<lang>/<dir>` becomes `<lang>/programs/<dir>`
  (`internal/discovery.inferPackageName`).
- `paths` are repo-root-relative globs matched with `internal/globmatch`, which
  supports `**` for "zero or more complete path segments".
- Both lists may be empty individually, but a gate with neither can never fire
  and is rejected at load time.
- Package clauses normally match the prerequisite-closed `affected_packages`
  set used by BUILD scheduling. The optional typed
  `"package_match_scope": "impact"` matches changed packages, their downstream
  dependents and test-trigger dependents, plus direct repository-input and
  package-local consumers, before build-only prerequisites are added. Only the
  Linux/Windows OS suites and Forme release gate opt in. Path clauses and
  force/self-change fail-open behavior are unchanged; an unavailable impact
  set selects all gates. See [VER-CI-DOCS-SUITE-SELECTOR](VER-CI-DOCS-SUITE-SELECTOR.md).

The `build-linux-os-suites` gate keeps that impact scope for deciding whether
its Linux package tests run. The delegated Forme cgroup root is also a host
prerequisite of the affected-package build step, so setup must run when either
the gate is selected or the current Linux worker's scheduled package closure
contains `typescript/forme-sandbox-core` or `typescript/forme-sandbox-linux`.
The existing Windows MSVC setup must likewise run when its existing toolchain
or OS-suite conditions select it, or the current Windows worker's closure
contains `typescript/forme-sandbox-windows`.

Read the downloaded build plan before either setup: a Linux PR-shard worker
reads its indexed `pr_shards` entry; a Windows PR-shard worker reads its
indexed `windows_pr_shards` entry; a full-build worker reads its indexed
`shards` entry; an unsharded worker reads the current platform's
`platform_overrides[os].affected_packages` when present, otherwise
`affected_packages`. A null affected-package set means all packages in the
plan. For shard entries,
`package_names` is the exact package closure executed by that worker. A missing
or malformed plan or selected shard is an error, not evidence that setup is
unnecessary. These host setups do not broaden the impact-scoped test gate or
change their existing privilege and toolchain behavior. The Windows selector
runs only on workers where the Windows package build runs, after Python setup;
it uses isolated mode so it only needs the Python standard library.

## Why every gate needs BOTH lists

This is the subtlety that makes a package-only registry wrong.

`internal/gitdiff.MapFilesToPackages` maps a changed file to a package only when
the file lies *under* that package's directory, and `sharedPrefixes` in
`main.go` is an empty slice. Consequently, changes under `code/specs/**`,
`code/fixtures/**`, `code/grammars/**`, and `code/scripts/**` map to **zero**
packages and never appear in `affected_packages`.

Nearly every gated job is a *staleness* check whose input lives in exactly those
trees:

- the D18F/D18P/D18Q/D18T jobs read manifests under `code/fixtures/`
- `ruby-grammar-regen-check` reads `.tokens`/`.grammar` sources under `code/grammars/`
- the PHY00/PHY01 Dart tests import fixtures by relative path *out of* their own
  package directory, into `code/specs/fixtures/phy00-phy01-v1/`

A package-only gate would skip the D18F job on a PR that changed only the D18F
manifest — precisely the drift that job exists to catch. The `paths` clause is
load-bearing, not decoration.

### Native consumers of a shared build-tool fixture

Scheduling the `contracts-build-tool-conformance` job for a shared fixture
change validates the neutral corpus but does not execute every native build-tool
consumer. For the exact path
`code/specs/fixtures/build-tool-v1/cases/discovery-language-registry.json`, the
build planner MUST seed all direct native consumers as changed package roots
before affected/prerequisite closure, both on its detect platform and in every
platform-specific build-plan override. The current direct consumers are
`dotnet/programs/build-tool-csharp`, `dotnet/programs/build-tool-fsharp`, and
`<language>/programs/build-tool` for `go`, `haskell`, `lua`, `perl`, `python`,
`ruby`, `rust`, `swift`, and `typescript`.

This is an exact fixture-to-consumer relation, not a general `code/specs/`
shared prefix or a forced full build. It applies to additions, modifications,
deletions, and renames of that path; ordinary changed package roots are united
with the fixture consumers. If a registered consumer is missing from the
discovered package set, planning MUST fail rather than silently omit its native
test. A new direct consumer of this fixture MUST extend the relation and its
drift test in the same change. The resulting affected plan and toolchain flags,
not merely the gate verdict, are the evidence that native tests can run.
For an explicitly single-language invocation, only consumers in that language
are seeded and checked; all-language CI retains the full twelve-consumer check.

The exact
`code/specs/fixtures/build-tool-v1/cases/discovery-duplicate-identity.json`
fixture has its own smaller direct-native-consumer relation: the Elixir, Go,
Ruby, Rust, Swift, and TypeScript build-tool fronts. Added, modified, deleted,
and renamed-source changes to that exact path MUST seed those six roots before
affected and prerequisite closure on detect, Linux, macOS, and Windows plans.
Ordinary changed package roots are united with the fixture roots. Explicit
single-language plans seed only the matching reader, and an applicable missing
reader MUST abort planning before any partial plan is written. Nested,
case-varied, backslash, extensionless, renamed-target, backup, and sibling paths
MUST NOT trigger the relation. A direct native reader added to or removed from
this fixture MUST update the relation and its source-reference drift test in
the same change. This six-reader mapping is independent of both the broader
language-registry mapping above and the CI-gate fixture family below.

The exact flat case family
`code/specs/fixtures/build-tool-v1/cases/ci-gate-selection-*.json` has a
separate direct-native-consumer relation: `go/programs/build-tool` (whose
`go test ./...` BUILD front runs `internal/cigates`) and
`python/programs/build-tool` (whose BUILD front runs the Python fixture
suite), plus `dotnet/programs/build-tool-csharp` and
`dotnet/programs/build-tool-fsharp` (whose native .NET test fronts replay the
neutral cases independently). Any changed path matching this family, including
the deleted source of a rename, MUST seed those four package roots before affected/prerequisite
closure on detect and every platform override. Ordinary changed roots are
united with these roots; sibling fixture domains and nested/lookalike paths
MUST NOT trigger them. Explicit C#, F#, Go, or Python single-language plans
seed only their own consumer; other single-language plans seed neither. An applicable
registered consumer absent from discovery MUST fail planning without writing
an incomplete plan. The emitted affected set and .NET/Go/Python toolchain flags
MUST demonstrate native scheduling with `force=false`. A new direct reader of
this family must extend the relation and its drift test together.

The exact flat case family
`code/specs/fixtures/build-tool-v1/cases/test-trigger-selection-*.json` has a
separate direct-native-consumer relation containing only
`go/programs/build-tool` and `rust/programs/build-tool`. Any exact flat JSON
case addition, edit, deletion, or renamed source MUST seed both roots before
affected and prerequisite closure on detect and every platform override.
Ordinary changed roots are united with them. Empty stems, nested paths,
backslash spellings, case variants, extensionless names, backups, and sibling
fixture domains MUST NOT trigger this relation. Explicit Go or Rust plans seed
only their own reader; other single-language plans seed neither. An applicable
missing reader MUST fail planning without writing a partial plan. Emitted
affected sets and Go/Rust toolchain flags demonstrate native scheduling with
`force=false`, and any new direct reader must update the relation and its
source-reference drift test together.

The exact flat case family
`code/specs/fixtures/build-tool-v1/cases/package-metadata-selection-*.json`
(the `metadata_policy: "package_local"` diff-selection variant) has its own
direct-native-consumer relation: `<language>/programs/build-tool` for Dart,
Go, Java, Kotlin and OCaml. Go replays the cases; the JVM, Dart and OCaml
cores dispatch every flat case by domain and must prove they skip the variant.
Any exact flat JSON case addition, edit, deletion, or renamed source MUST seed
those roots before affected and prerequisite closure on detect and every
platform override, united with ordinary changed roots. Empty stems, nested
paths, backslash spellings, case variants and backups MUST NOT trigger it, an
explicit single-language plan seeds only its own reader, and an applicable
missing reader MUST fail planning without writing a partial plan. A new direct
reader must update the relation and its source-reference drift test together.

Package-local metadata also narrows what gates see. Adding or editing a
package's root `CHANGELOG.md`, `CHANGELOG.d/*.md`, `required_capabilities.json`,
`effect_certificate.json`, `assurance_report.json` or `evidence/` data
affects that package and its prerequisites but not its dependents
(`code/specs/12-build-system.md`, "Package-local metadata"). A gate still
fires on the file's path or on the owning package; a gate that only listed a
dependent of the owner no longer fires for such a change.

The exact flat case family
`code/specs/fixtures/build-tool-v1/cases/toolchain-detection-*.json` MUST
likewise seed every direct native toolchain-detection reader before affected
and prerequisite closure. Its current consumers are
`dotnet/programs/build-tool-csharp`, `dotnet/programs/build-tool-fsharp`, and
`<language>/programs/build-tool` for Elixir, Go, Haskell, Lua, Perl, Python,
Ruby, Rust, Swift, and TypeScript. The relation applies on detect and Linux,
macOS, and Windows build-plan overrides for added, modified, deleted, and
renamed fixture paths, including the deleted source of a rename. Only a flat
filename with a nonempty stem after `toolchain-detection-` and a final `.json`
extension belongs to this family; nested, case-varied, backup-suffixed, and
sibling fixture paths MUST NOT seed these roots. Ordinary changed package
roots are united with the fixture roots; the change MUST NOT force a full
build. An explicit single-language plan seeds and validates only its own
applicable consumer. Missing applicable registered consumers MUST abort
planning before any partial plan is emitted. The unforced affected sets and
toolchain flags MUST demonstrate scheduling on all three platforms; C# and
F# remain distinct package roots but share the canonical `dotnet` toolchain
flag. Every new direct native reader MUST extend this relation and a
source-reference drift test in the same change.

The flat `code/specs/fixtures/build-tool-v1/cases/source-collection-*.json`
family has three bounded direct-native-consumer relations. The seven
package-local cases (neither `repository-` nor `shared-input-` after the
`source-collection-` prefix) MUST seed `dotnet/programs/build-tool-csharp`,
`dotnet/programs/build-tool-fsharp`, and `<language>/programs/build-tool` for
Elixir, Go, Haskell, Lua, Perl, Python, Ruby, Rust, Swift, and TypeScript. Rust
currently names only two of those seven cases; selecting its front for the
whole local subfamily is intentional conservative over-selection. The nine
`source-collection-repository-*.json` cases MUST seed only C#, F#, and Swift
build-tool roots. The four `source-collection-shared-input-*.json` cases MUST
seed only C# and F# build-tool roots. These relations record native test
readers, not a claim that every front replays every fixture in its subfamily.
The shared `contracts-build-tool-conformance` gate remains responsible for
all cases, including cases with no native reader.

### Content-only PRs and the source-input registry

The language source-input registry enumerates blog, products and landing-page
data files one by one, and the conformance runner test
`test_language_source_input_registry_covers_reviewed_repository_inputs` fails
when one is missing. A post maps to no build-tool package and running the full
`contracts-build-tool-conformance` job per post is too heavy, so the step gate
`contracts-build-tool-source-registry` selects those directories and runs only
that single test in `consumer-validation`. The step is skipped when the full
conformance step already runs, requires exactly one test to run, and the
`ci-gate` roll-up rejects a missing or malformed selector output.

Only a flat filename with a nonempty stem after its most specific prefix and
a final `.json` extension belongs to one of these subfamilies. Classify
`repository-` and `shared-input-` before the package-local fallback; empty
subfamily stems, nested paths, backslash spellings, wrong case, backups, and
sibling fixture families MUST NOT seed these roots. The relation applies to
added, modified, deleted, and renamed paths, including the deleted source of
a rename. On detect and all Linux, macOS, and Windows plan overrides, union
the applicable native roots with ordinary changed package roots before
affected/prerequisite closure without forcing a full build. Explicit
single-language plans seed and validate only readers in that language.
Missing applicable registered roots MUST fail before an incomplete plan is
written. The unforced affected set and toolchain flags MUST demonstrate
native scheduling; C# and F# are separate roots sharing the `dotnet` flag.
A new direct native reader or changed native fixture roster MUST update the
relation and its source-reference drift test together.

The exact flat `code/specs/fixtures/build-tool-v1/cases/graph-*.json` and
`code/specs/fixtures/build-tool-v1/cases/diff-selection-*.json` families have
eight and twelve checked cases respectively. Any added, modified, deleted,
or renamed path in either family, including the deleted source of a rename,
MUST seed their twelve direct native readers before affected/prerequisite
closure: `dotnet/programs/build-tool-csharp`,
`dotnet/programs/build-tool-fsharp`, and `<language>/programs/build-tool` for
Java, Kotlin, Dart, OCaml, Go, Haskell, Perl, Python, Swift, and TypeScript.
Java, Kotlin, Dart, and OCaml tests discover `cases/*.json` by decoded `graph` and
`diff_selection` domains and pin all twenty IDs; they are real native readers
even without literal fixture filenames. OCaml is still an emerging lane, and
these fixtures exercise process-free cores only in
Java/Kotlin/Dart/OCaml/TypeScript, not complete build-tool front doors or
neutral adapters. TypeScript adopts both closed fixture families through its
pure graph/diff-selection seam and the same bounded match-work contract.

Classify raw Git paths without OS cleanup. Only the exact prefix, a nonempty
flat stem, and a final lower-case `.json` extension belong to either family;
nested paths, backslash spellings, empty stems, case variants, backups, and
sibling fixture domains MUST NOT seed these roots. Ordinary changed package
roots are united with the native readers, without forcing a full build.
Detect and Linux, macOS, and Windows plan overrides MUST schedule applicable
readers. Explicit single-language planning seeds and validates only that
language's reader. A missing applicable discovered root MUST fail before any
partial plan is emitted. Unforced affected sets and toolchain flags MUST
demonstrate scheduling; C# and F# are distinct roots sharing `dotnet`.
New native readers or case rosters MUST update the exact relation and a
source-reference drift test together, including dynamic domain enumeration.

The twenty-six flat `code/specs/fixtures/build-tool-v1/cases/resolution-*.json`
cases have a heterogeneous native reader relation. A changed case MUST seed
only its direct test fronts, before affected/prerequisite closure. The following
abbreviations denote `<language>/programs/build-tool`: G=Go, H=Haskell,
L=Lua, P=Perl, Y=Python, B=Ruby, R=Rust, S=Swift, T=TypeScript.

| Case stem after `resolution-` | Direct readers |
| --- | --- |
| `build-deps-comment` | G, H, B |
| `dart-field-aware`, `dotnet-cross-language-field-aware`, `haskell-field-aware` | G, H, Y |
| `dotnet-csharp-field-aware`, `dotnet-fsharp-field-aware`, `gradle-java-field-aware`, `gradle-kotlin-field-aware` | G, H, Y |
| `ecosystem-scoped-aliases` | G, Y |
| `elixir-field-aware`, `go-field-aware`, `perl-field-aware`, `ruby-field-aware`, `swift-field-aware`, `typescript-field-aware` | G, H |
| `rust-field-aware` | G, H, L, P, Y, B, R, S, T |
| `elixir-program-package` | B, R |
| `elixir-self-edge` | R |
| `lua-cycle`, `lua-field-aware`, `lua-program-package`, `python-diamond`, `python-field-aware` | H |
| `lua-utf8`, `lua-invalid-utf8` | G, H, L, P, B, R, S, T |
| `ocaml-field-aware` | G |

The case-to-reader map MUST match the checked-in resolution corpus exactly:
new valid flat cases are unknown, not neutral-only, until classified. Reader
drift checks MUST include Haskell's dynamically assembled Gradle/.NET case
names and Rust's package-local `src/resolver.rs` test module. Classify raw Git
paths without OS cleanup; nested or backslash paths, empty stems, case
variants, backups, and sibling domains do not match. Added, modified, deleted,
and renamed paths (including the deleted source) participate. Ordinary package
changes unite with the fixture roots without forcing a full build. Explicit
language filters seed only applicable readers; a missing applicable root or
unknown valid case MUST fail before a partial plan is emitted. Linux, macOS,
and Windows plans MUST expose the selected affected roots and toolchain flags.

The eleven flat `code/specs/fixtures/build-tool-v1/cases/hashing-cache-*.json`
cases have this exact native reader relation. C and F are the distinct
`dotnet/programs/build-tool-csharp` and `dotnet/programs/build-tool-fsharp`
fronts; L, G, P, Y, B, S, and T denote the Lua, Go, Perl, Python, Ruby,
Swift, and TypeScript `<language>/programs/build-tool` fronts.

| Case stem after `hashing-cache-` | Direct readers |
| --- | --- |
| `corrupt` | C, F, L, Y, T |
| `hit` | C, F, L, Y |
| `missing` | C, F, L, G, P, Y, B, S |
| `dependency-change-after`, `dependency-order-before`, `failed-prior-record` | C, F, L, B |
| `local-boundary-union` | C, F, L |
| `shared-input-conduit-after`, `shared-input-conduit-before`, `shared-input-sha256-native-after`, `shared-input-sha256-native-before` | C, F, L |

C#/F# enumerate the entire checked glob; Lua lists all eleven; Python
constructs its three state names dynamically; Ruby filters the checked glob by
the exact three dependency-adversarial case IDs in addition to its existing
missing-record case. The relation MUST track those test-source references,
including dynamic readers, and the checked corpus roster. New valid flat cases
MUST fail closed until classified, not silently
fall back to the neutral gate alone. Added, modified, deleted, and renamed
paths (including the deleted source) participate, but nested, backslash,
case-varied, and backup lookalikes do not. The selector MUST keep ordinary
changed package roots, honor an explicit language filter, and seed only
applicable native readers on Linux, macOS, and Windows without forcing a
full build. Missing applicable roots or unknown cases MUST fail before a
partial plan is emitted. C and F share the `dotnet` toolchain, while each
remains a separately selected native test front. Some readers assert digest
slices rather than the full neutral cache-decision result.

The twenty-two flat `code/specs/fixtures/build-tool-v1/cases/validation-*.json`
cases have the following closed native validator relation. C/F are the distinct
`dotnet/programs/build-tool-csharp` and `dotnet/programs/build-tool-fsharp`
fronts; E/H/L/P/Y/B/R/S/T denote the Elixir, Haskell, Lua, Perl, Python,
Ruby, Rust, Swift, and TypeScript `<language>/programs/build-tool` fronts;
G denotes Go.

| Case stem after `validation-` | Direct readers |
| --- | --- |
| `orphan-crates-clean`, `orphan-crates-unlisted`, `orphan-exemptions-invalid`, `orphan-exemptions-stale` | C, F, E, H, L, P, Y, B, R, S, T |
| `tracked-artifacts-aliases`, `tracked-artifacts-clean`, `tracked-artifacts-forbidden`, `tracked-artifacts-invalid`, `tracked-artifacts-unicode-boundaries` | C, F, E, H, L, P, Y, B, R, S, T |
| `orphan-package-root-exemptions-invalid`, `orphan-package-root-exemptions-stale`, `orphan-package-roots-clean`, `orphan-package-roots-unlisted`, `lua-windows-sibling-parity-absent` | G |
| `clean-build`, `clean-full`, `dependency-oracles`, `identity-manifest-ambiguous`, `missing-build`, `path-unsafe`, `starlark-declarations-invalid`, `toolchain-unsupported` | neutral gate only |

This map MUST match the checked corpus and native test sources, including
Perl's dynamically constructed fixture names. A new valid flat case is
unknown, not implicitly neutral-only, and MUST fail before a partial plan.
Added, modified, deleted, and renamed paths (including the deleted source)
participate; nested paths, backslash spellings, empty stems, case variants,
backup files, and other fixture domains do not. Ordinary changed package
roots unite with direct readers without forcing a full build. Explicit
language filters select only applicable readers; missing applicable roots
fail before planning. Linux, macOS, and Windows plans MUST expose unforced
affected roots and toolchain flags; C/F share `dotnet` but remain separate
fronts. Neutral-only cases still run the shared fixture gate.

The five flat `code/specs/fixtures/build-tool-v1/cases/plan-*.json` cases
have this closed direct native plan-reader relation. Y denotes
`python/programs/build-tool`; T denotes `typescript/programs/build-tool`.

| Case stem after `plan-` | Direct readers |
| --- | --- |
| `replace-existing` | Y |
| `portable-package-path` | T |
| `affected-empty`, `affected-null`, `future-version` | neutral gate only |

The relation MUST match the checked five-case corpus and native test-source
references; the neutral conformance runner is not a native BUILD reader. A
new valid flat case is unknown and MUST fail before a partial plan is emitted.
Added, modified, deleted, and renamed paths (including the deleted source)
participate. Nested paths, backslash spellings, empty stems, case variants,
backup files, and sibling fixture domains do not. Ordinary changed package
roots unite with direct readers without forcing a full build. An explicit
language filter selects only applicable readers; a missing applicable BUILD
root fails atomically. Linux, macOS, and Windows plans MUST expose the
unforced affected roots and Python/TypeScript toolchain flags. The three
neutral-only cases still run the shared fixture gate.

## Evaluation

A gate is **required** when ANY of the following holds:

1. `force` is set, or the affected set is `null` (git diff unavailable)
2. the run is a main-branch push
3. `.github/workflows/ci.yml` changed
4. `code/specs/data/ci-gates.json` changed
5. `packages` intersects the affected closure
6. any changed file matches a `paths` glob

Rules 1 and 2 preserve the existing "main forces everything" behavior, so a gate
that is wrong on a pull request is still caught on merge. Rules 3 and 4 are
self-tests: a change to the gating machinery runs everything it gates, mirroring
the `workflow_changed()` escape hatch already present in the six
`code/scripts/*_ci_acceptance.py` scripts.

Rule 5 uses the **affected closure** — changed packages plus their transitive
dependents, as computed by `directedgraph.AffectedNodes` — so listing only the
packages a job directly exercises is sufficient; the graph supplies the rest.

### Leaving the human-languages corpus out of most checkouts

`code/learning/human-languages` is about 740 MB in 313,000 files, roughly 60% of
the repository, and almost nothing reads it. Checking it out cost a Linux job
about 210 s, a macOS job 320 s and a Windows job 390 s before any work began, on
every job, every push. `ci.yml` now defines `LEAN_SPARSE_PATTERNS` once at the
top and uses it as a non-cone sparse checkout (cone mode cannot say "everything
except this directory"):

```text
/*
!/code/learning/human-languages/
/code/learning/human-languages/_fonts/
```

`_fonts` (2.4 MB) stays because `rust/font-subset`, `glyph-parser` and `pdf`
read it. Every sparse checkout also sets `filter: blob:none`; without it git
still downloads every blob and only the working tree shrinks.

Who gets the full tree:

| Job | Checkout |
|---|---|
| `detect` | sparse. The planner needs file names and the `ci.yml` diff, not corpus contents; the plan and all seven acceptance outputs were byte-identical with and without the corpus, including for a diff that changes it |
| `contracts` | full, always. It runs the tests that read the corpus and, now, the double-encoding scan of the corpus (`check_mojibake.py` used to scan it in `detect`) |
| `build` | sparse, unless the `human-language-corpus` gate fires or the run is a full build |
| every other gated job | sparse |
| `ocaml-capability-gate` | unchanged: its checkout inputs are a reviewed OCaml contract |

The `human-language-corpus` gate lists the packages that read the corpus
(`typescript/human-language-data`, `typescript/programs/language-ladder`,
`typescript/script-ductus`). It fires whenever one of them is in the affected
closure, on every `ci.yml` change, and on forced and main builds. It has no path
glob for the corpus on purpose: a corpus-only change affects no package, so its
build needs no corpus, and a glob would fire the gate for every such diff,
which `TestPathShardedLanguageDiffsStaySelective` forbids, and exceed the
matcher's work limit at about 10,000 changed corpus paths.

`code/scripts/tests/test_human_language_corpus_consumers.py` keeps the list
honest. It finds every package or program that mentions the corpus (other than
`_fonts`) and fails unless the package is in the gate or in a short
`MENTION_ONLY` list of build tools that only carry the path as data. A new
reader that is not listed would pass locally and fail in CI, so this test makes
the omission fail on the PR that introduces it.

For a local clone, the same idea works with
`git clone --filter=blob:none --sparse` and
`git sparse-checkout set --no-cone '/*' '!/code/learning/human-languages/'`.

### D18S Windows applier native acceptance

The `build-windows-os-suites` gate MUST also include affected packages
`rust/chief-of-staff-windows-sandbox` and `rust/chief-of-staff-spawn-isolation`.
The first holds the D18S Windows AppContainer applier, whose
`tests/confinement.rs` runs only on Windows. The second holds
`VerifiedExecutable`'s Windows half, tested by `tests/verified_exec_windows.rs`.
Without the gate, a change to either compiles and lints on `windows-2025` but
never runs those tests: the job is green and proves nothing about them.

It MUST also include `rust/chief-of-staff-daemon-secret-file` and
`rust/chief-of-staff-agent-broker` (D18S P2.8b-1). The first holds the Windows
owner-only key-file policy a broker's keys pass through; the second holds the
broker's Windows key adoption. Both have tests that run only on Windows.

It MUST also include `rust/chief-of-staff-broker-launcher`,
`rust/chief-of-staff-process-supervisor` and `rust/chief-of-staff-broker-e2e`
(D18S P2.8b-2). The launcher holds the Windows broker launch through the
applier, and the supervisor holds the broker child it ends. `broker-e2e`'s
supervised tests run the confined broker end to end on Windows. A change to
any of the three must run those tests natively.

It MUST also include `typescript/ir-to-jvm-class-file`. Its secure class-file
writer has a Windows-only walk (path checks, reparse-point rejection, temp file
plus replace) because Windows Python cannot open a directory or use `dir_fd`.
A TypeScript change sets no Windows toolchain flag, and main builds only on
Linux, so without the gate that walk runs natively only when some unrelated
gated package happens to share the PR. That is how its original breakage sat
latent from #829 until #17722.

### Go capability analyzer native Windows acceptance

The `build-windows-os-suites` gate MUST include only
`go/ca-capability-analyzer` for this addition. Its
`ordering_windows_test.go` contains path-ordering behavior that requires
native Windows semantics; the exact affected analyzer package must reach the
Windows `BUILD_windows` test recipe. Do not enable the general Windows suite
for all Go packages. Keep the existing Windows suite package owners unchanged.

The gate's package list controls a runner flag; the build plan independently
controls which packages that runner builds. An analyzer-only plan must set
`RUN_WINDOWS_OS_SUITES`, select exactly one unsharded `windows-2025` matrix
row, and make the ordinary `Build and test affected packages` step condition
true. Its populated Windows affected-package list must contain the analyzer so
the selected build dispatches `BUILD_windows`. An unrelated Go-only plan must
keep that gate false and produce zero Windows rows; populate the Linux, macOS
and Windows affected-package lists so the workflow's missing-plan fail-safe
cannot mask a routing failure. Test both plans with the production registry
evaluator and CI selector, not hard-coded gate values. Existing macOS/Windows
owners and normal Linux/macOS selection must remain intact.

A registry-only route change may not place the analyzer in its own affected
package set, because the registry lives outside the analyzer package. Its
selector replay proves the package-owner rule, Windows matrix and build-step
condition only; it does not prove the analyzer recipe ran. The route remains
pending native analyzer acceptance until the route and the Windows-specific
analyzer regression coexist on one exact tested head. That native run must show
the analyzer in the Windows plan, a non-skipped affected-package step, the
actual `BUILD_windows` recipe and native test command/result. A queued,
skipped or zero-job result, matrix inclusion alone, Linux replay or
cross-compilation is not native Windows evidence.

Related work: issue #21041 is part of #20869. Completed macOS route #20974 is
separate; #20955 tracks the front-path identity regression. Do not duplicate
#21005 source or claim it ran on Windows until the exact combined head does.

### Windows recipe changes prove themselves on the pull request

The `build-windows-recipes` gate (BUILD-002) has no `packages`, only `paths`:
`code/packages/**/BUILD_windows` and `code/programs/**/BUILD_windows`. A pull
request that changes any Windows recipe therefore sets
`run_build_windows_recipes`, which does two things in `ci.yml`: it adds the
Windows leg to the pull-request build matrix, and it lets that leg's "Build and
test affected packages" step run. Both used to depend on a native toolchain
flag, so a recipe edit could merge without ever running on Windows and was only
exercised by the next daily cross-OS build, a day later.

What the Windows leg builds is the planner's own Windows closure
(`platform_overrides.windows.affected_packages`): the package whose recipe
changed plus its dependents. The Linux closure is unaffected, because a
`BUILD_windows` file is not read there. Toolchains follow the same closure
(`languages_needed` is computed across platforms), so editing a Haskell recipe
installs GHC on the Windows runner. A change to an ordinary `BUILD`,
`BUILD_mac_and_linux` or a source file does not fire the gate, so pull requests
that do not touch a Windows recipe pay nothing.

Size a change to what one runner can prove: a recipe edit across dozens of
packages builds all of them and their dependents on one Windows runner, under
the step's 300 minute ceiling. Roll large recipe changes out in batches.

### Closure compiler native Windows acceptance

The Windows general package-test step is conditional on
`build-windows-os-suites` (or another native toolchain requirement); a Rust
toolchain flag alone does not run that step. The gate MUST include affected
package `rust/programs/closurec` so compiler and dependency changes execute its
Windows publication and ACL regressions. Its path clause MUST also include
`code/specs/CV02-checked-bounded-provenance-graphs.md`. That exact specification
path MUST also seed `rust/programs/closurec` as a changed package root on Linux,
macOS and Windows, so a specification-only change selects both its native test
command and the Rust toolchain. Planning MUST fail if that consumer is missing
from discovered packages. An explicitly non-Rust single-language invocation
does not seed or require the Rust consumer. Union this root with ordinary package
edits without forcing unrelated packages; deleted or renamed source paths still
trigger the exact relation. Near-matching specification paths do not.
Both gate clauses are exercised through the real evaluator. Emitted-plan tests
must verify the compiler, Rust toolchain and Windows step gate together for a
specification-only diff; an unrelated Rust affected set must not enable the gate.
An OS-labelled green job whose compiler test step was skipped is insufficient
native acceptance evidence. Linux/macOS ordinary package tests already execute
on their selected matrix legs.

### VOS core Rust packages get native Windows runtime coverage on incremental PRs

The ordinary Windows package-test step is intentionally skipped for a Rust-only
change: its condition is limited to other Windows toolchain and native-suite
selectors. A Rust toolchain flag can therefore add a Windows matrix row and
install Rust 1.100.0 while no Rust runtime test runs there. The incremental PR
matrix MUST add one bounded native runtime step for the fixed core owner set:

| Canonical build-plan package | Cargo package / manifest |
| --- | --- |
| `rust/warrant-grammar` | `coding_adventures_warrant_grammar` in `code/packages/rust/Cargo.toml` |
| `rust/ca-assurance-report` | `coding_adventures_ca_assurance_report` in `code/packages/rust/Cargo.toml` |
| `rust/test-bootstrap` | `coding_adventures_test_bootstrap` in `code/packages/rust/Cargo.toml` |
| `rust/vos-manifest` | `vos-manifest` in `code/packages/rust/Cargo.toml` |
| `rust/programs/vos-link` | `vos-link` in `code/programs/rust/vos-link/Cargo.toml` |

Selection MUST use the validated Windows affected-package set from the emitted
build plan. A Windows platform override is authoritative when present; when it
is absent, use the top-level affected-package set. An explicit empty list selects
no core package. A null or otherwise unbounded affected set selects the entire
five-package allowlist conservatively. Malformed plan/override/list data MUST
fail closed; it cannot silently produce an empty selection. The conservative
five-package dispatch is marked invalid and the final outcome guard fails, even
if those tests happen to pass. Only these exact canonical identifiers may be
dispatched. This bounded lane MUST NOT select Warrant adopters, `Any`, or
unrelated Rust packages.

A nonempty selection MUST add the Windows runner to an incremental pull-request
matrix and install the pinned Rust 1.100.0 toolchain even if the global Rust
toolchain flag is false. Run `cargo test` for the selected workspace packages and
for `vos-link` only when its canonical program identifier is selected. These are
runtime tests, not compile-only checks. A nonzero Cargo status fails the native
step. The matrix planner must publish both the selected canonical identifier list
and its required boolean; an unconditional final outcome guard must reject
malformed, duplicate, unknown, mismatched, missing, skipped, cancelled, or failed
native results when any core package was selected. The planner must assert that
this selection produces Windows rows of which exactly one runs the VOS runtime
step: the unsharded `windows-2025` row, or Windows PR shard index 0 when the
Windows leg is split (see "Adaptive Windows pull-request sharding" in
[`build-plan-sharding.md`](build-plan-sharding.md)). The runtime step and its
unconditional outcome guard are both conditioned on that primary row
(`matrix.pr_shard != true || matrix.shard_index == 0`), so the guard runs
exactly where the step runs and still rejects a skipped or failed result
there. The final result gate must require success of the selected Windows
build aggregate, which covers every Windows shard. A green required aggregate
with the Windows rows omitted, the primary row missing, or the native test
skipped is insufficient evidence.

This bounded step applies only to incremental pull requests, including
adaptive-sharded PRs, whether only Linux or also Windows is split. Preserve
Linux and macOS plans and the meaning of existing full-build, push, manual, and
schedule workflows. In particular, do not repeat this step on all 15 Windows
cross-OS full-build shards; existing full-build package recipes retain their
current behavior. A full-build-labeled PR remains Linux-only under existing
policy and does not supply native Windows receipt evidence. Tests must execute
the production matrix planner and assert selector-to-Windows-row, selector-to-
Rust-setup, selector-to-runtime-command, and strict outcome-to-required-build
rollup behavior, including false-green mutations. They must cover Windows
override/fallback, empty/unbounded/malformed selections, an unrelated Rust
package, and preservation of the two/three-shard adaptive Linux matrix. They
must also cover a split Windows leg: a planner mutation that leaves no primary
Windows row, or that makes two rows primary, must be rejected, and a step
condition that drops the primary-row predicate must fail the contract test.

**Amended 2026-12-22 (owner decision).** This section previously read: "The
planner must assert that this selection produces exactly one unsharded
`windows-2025` row for an incremental PR" and "This bounded step applies only
to incremental pull requests, including adaptive-sharded PRs (where the Windows
row remains one unsharded row)." That wording was written when the Windows PR
leg was never split. It made Windows sharding impossible for exactly the deep
Rust changes that need it: a replay of #21934's lexer change selects all five
core packages, and that PR's single Windows job hit the 6-hour job limit. What
the rule protects is that the native runtime runs once, on one row, and that
its result cannot be lost; "exactly one row runs the step" keeps that, and the
gate still requires every Windows shard to succeed, so VOS coverage does not
weaken.

### Go capability analyzer native macOS tests (daily only)

No registry gate may add a macOS row to a pull-request build matrix. The
`build-macos-os-suites` gate that used to do so (for `go/ca-capability-analyzer`,
`typescript/forme-sandbox-core`, `typescript/forme-sandbox-macos`, the ADJ
containment script and FM02) was removed: GitHub-hosted macOS runners are scarce
enough that PR macOS legs queued for hours and were mostly cancelled before a
runner picked them up, so they held pull requests without producing evidence.

The analyzer's package tests still exercise path and architecture behavior that
differs on macOS, including physical test-owned temporary roots and the native
architecture selector, and the Forme and ADJ suites remain gated on
`runner.os == 'macOS'`. They run in the daily cross-OS full build
(`cross_os_full`), which repeats every Linux shard on `macos-latest`. A
macOS-only regression therefore reaches main and is caught by that run, up to a
day later, and is fixed forward. The real registry evaluator MUST show that no
gate id names macOS and that analyzer, Forme-sandbox and ADJ-containment changes
fire no such gate, and the production build-matrix planner MUST emit no
`macos-latest` row for a pull request, even with a stale `RUN_MACOS_OS_SUITES`
flag in its environment.

### Portable evaluation boundary

The registry decision is a process-free build-tool domain named
`ci_gate_selection`. Its input is a validated in-memory registry, a nullable
affected-package set, a nullable changed-file list, and `force`. Its result is
one record per gate, sorted by gate id, containing the id, the boolean verdict,
and the deterministic `run_` output name.

`null` and an empty list are deliberately different. A `null` affected set or
changed-file list means change detection was unavailable and MUST fail open;
an empty list means change detection succeeded and found nothing. Implementations
MUST evaluate every gate and MUST NOT omit false verdicts.

When neither snapshot is `null`, `force` is false, and no changed path is one
of the fixed gating-machinery sentinels below, evaluation applies one fixed
operation-wide ceiling of 50,000,000 path-selection work units. After registry,
identifier, output-name, and glob validation, but before package intersection
or any matcher call, implementations MUST deduplicate identical path patterns
and preflight every distinct pattern/changed-file pair. A pair first costs the
Unicode-scalar lengths plus one separator unit for every literal leading and
trailing path segment outside the pattern's first-to-last wildcard segment. If
those literal segment bounds cannot match the path, the pair is rejected
without a glob call. Every remaining candidate additionally costs
`(pattern Unicode-scalar count + 1) * (changed-file Unicode-scalar count + 1)`.
The full candidate product is charged even when a package intersection or an
earlier path match could determine the verdict. Checked arithmetic is required:
exactly 50,000,000 units proceeds, while overflow or any larger total returns
an empty result with exactly one error diagnostic
`CI_GATE_MATCH_LIMIT_EXCEEDED` and performs zero matcher calls. A successful
oracle expectation MUST reject an adapter error rather than treating it as an
alternative outcome.

Force, either `null` snapshot, and the fixed gating-machinery sentinels are
reviewed run-all paths: they return every gate as true before match-work
preflight. Invalid registries and invalid globs retain precedence over both
that bypass and the ceiling. A limit error is a hard planning failure; the
front door MUST write neither a partial plan nor partial gate outputs.

A CI adapter MAY respond to exactly `CI_GATE_MATCH_LIMIT_EXCEEDED` by starting a
second, explicit operation with `force=true`. This is a conservative run-all
fallback, not recovery of the failed operation: the adapter MUST discard any
first-operation output, MUST make the fallback visible in its log, and MUST NOT
retry any other diagnostic this way. The portable core and first operation keep
the ceiling, zero matcher calls, empty result, and no-partial-plan contract
unchanged.

The portable core owns exact package intersection, the repository-relative glob
grammar implemented by `internal/globmatch`, output-name mapping, and these
fixed machinery sentinels:

- `.github/workflows/ci.yml`
- `code/specs/data/ci-gates.json`
- `code/programs/go/build-tool/internal/cigates/`
- `code/programs/go/build-tool/internal/globmatch/`
- `code/programs/go/build-tool/internal/gitdiff/`
- `code/programs/go/build-tool/main.go`

Registry file I/O, Git diff acquisition, dependency-graph construction,
`$GITHUB_OUTPUT`, workflow scheduling, and branch-protection policy remain
outside this pure boundary. The language-neutral fixtures validate a closed
registry before evaluation; native registry loaders remain responsible for
rejecting future schema versions, invalid ids or scopes, missing descriptions,
gates with neither packages nor paths, and ids whose hyphen-to-underscore
mapping would collide on the same output name.

The exact-main front-door audit at
`8fe279a38603d7a53147624d65d6ecf288585199` found:

| Front door | Native `ci_gate_selection` | Delivery owner |
|---|---:|---|
| C# / F# shared engine | no | `build-tool-csharp-fsharp-ci-gate-selection-conformance` |
| Elixir | no | `build-tool-elixir-ci-gate-selection-conformance` |
| Go | yes; consumes all neutral cases | this corpus/oracle tranche |
| Haskell | no | `build-tool-haskell-ci-gate-selection-conformance` |
| Lua | no | `build-tool-lua-ci-gate-selection-conformance` |
| Perl | no | `build-tool-perl-ci-gate-selection-conformance` |
| Python | no | `build-tool-python-ci-gate-selection-conformance` |
| Ruby | no | `build-tool-ruby-ci-gate-selection-conformance` |
| Rust | no | `build-tool-rust-ci-gate-selection-conformance` |
| Swift | no | `build-tool-swift-ci-gate-selection-conformance` |
| TypeScript | no | `build-tool-typescript-ci-gate-selection-conformance` |

For the C#/F# owner, the portable evaluator lives in the C# build-tool
assembly, separate from graph/diff selection. The F# build tool exposes an
explicit language-native facade over that reviewed shared engine; both native
test projects independently replay the complete neutral `ci_gate_selection`
corpus and reject result/diagnostic drift. The evaluator accepts only inert
in-memory records, validates the full registry before any run-all shortcut,
and never acquires Git, filesystem, process, workflow, or output authority.
Register both native fixture readers in the Go build-plan selector in the same
change, so a fixture-only diff schedules their actual package tests on all
supported CI platforms.

Java/Kotlin, Dart, and OCaml remain owned by their existing build-tool creation
and promotion items; the final CI gate aggregate depends on those owners as
well as every explicit current-front-door leaf.

### Python process-free adoption

The Python build tool's `ci_gate_selection` owner exposes a typed pure function
over a caller-supplied, already-validated registry and nullable in-memory
affected-package and changed-file snapshots. The function returns every gate
in ID order, including false verdicts, or one stable
`CI_GATE_MATCH_LIMIT_EXCEEDED` diagnostic with no partial gate list. It uses the
existing portable `glob_match` implementation, not host path matching. Python
`len()` counts Unicode scalars for the preflight; the complete operation-wide
charge is computed before the first matcher invocation, even if an early gate
or package intersection would otherwise decide the result. The entire checked-in
`ci-gate-selection/*.json` neutral case set must be discovered by ID and replayed
through this production function in package-local tests. Fixture decoding and
any registry file I/O remain in tests or future reviewed front-door adapters,
not in the pure operation. This adoption does not mark a neutral execution
adapter ready.

### Fail open

Every ambiguity resolves to `true`. A malformed registry is a hard error at plan
time rather than a silent all-`false`. The asymmetry is deliberate: a false
positive wastes one job, a false negative lets a regression through. Per
`lessons.md`, *"when a gate is derived by pattern-matching a build script, the
failure mode is silence — a package that matches nothing is indistinguishable
from a package that passed."*

The validated match-work ceiling is likewise a hard error rather than an
ambiguous selection. Continuing would permit attacker-shaped matching work,
and emitting partial outputs would make the gate set internally inconsistent.

## Outputs

The evaluated map is published two ways.

**In the build plan.** An optional top-level `ci_jobs` object:

```json
{ "ci_jobs": { "ruby-grammar-regen-check": false, "d18f-message-conformance": true } }
```

This is an additive optional field. `build-plan-v1.schema.json` sets
`additionalProperties: true`, and `build-plan-v1.md` lists adding an optional
top-level field as NOT requiring a schema version bump — the same treatment
`platform_overrides` and `shards` received.

**As GitHub Actions step outputs.** One line per gate on `$GITHUB_OUTPUT`:

```
run_ruby_grammar_regen_check=false
run_d18f_message_conformance=true
```

Job ids are lowercased with `-` replaced by `_` and prefixed with `run_`,
because Actions output names cannot contain hyphens. The `run_` prefix keeps
them distinct from the existing `needs_<lang>` toolchain flags, which
`internal/validator.validateCIFullBuildToolchains` asserts on separately.

## Native Go build-tool resolver regression (VOS-D199)

The Go build tool has an OS-sensitive Cargo path and manifest resolver. A change
to `code/programs/go/build-tool` must schedule a focused native resolver suite on
`windows-2025`; the ordinary Linux build remains in place. The `macos-latest`
leg of the same job runs only in the daily cross-OS full build
(`cross_os_full`): hosted macOS runners are scarce enough that this 3-minute
leg was waiting one to three hours on every selected pull request and main
push, so a macOS-only resolver regression is caught by the daily run, up to a
day after it merges.
This is a distinct gate, not a reason to run every affected Go package on every
platform. The job key is `go-build-tool-native-resolver`, and its registry entry
uses the exact owning package `go/programs/build-tool` plus raw changed-path
patterns for `code/programs/go/build-tool/**`, `.github/workflows/ci.yml`,
`code/specs/ci-gate-registry.md`, `code/specs/data/ci-gates.json`, the D190
resolver's external `resolution-go-field-aware.json` test input, and its selector
test. The normal package/path union and rename/deletion semantics apply.
Unavailable change lists select all gates; malformed registries and planning
errors fail detection. Neither case may silently produce a false selector.
Changes to unrelated Go packages do not select this native resolver gate.

Each native leg uses Go `1.26.1`, read-only module resolution
(`GOFLAGS=-mod=readonly`), and runs the resolver package tests from
`code/programs/go/build-tool`:

```sh
go test -timeout=15m -count=1 ./internal/resolver -v
```

Keep the test suite's existing strict one-second assertion and its 1 MiB manifest,
256-line entry, and 64 KiB entry limits unchanged. Give the job a finite 25-minute
outer timeout, and retain the complete command output in the Actions job log. Pin
the existing checkout action at `3d3c42e5aac5ba805825da76410c181273ba90b1` and
Go setup action at `b7ad1dad31e06c5925ef5d2fc7ad053ef454303e`; use
`contents: read`. Do not introduce a write token or a new dependency.

The selected flag is `run_go_build_tool_native_resolver`. Add the native job to
the stable CI gate's dependencies. Selector controls must cover the Go build-tool
package, resolver source/tests, module/dependency files, CI selector/workflow paths,
renames/deletions, and unrelated Go package changes. Rollup controls must show that
a selected but missing, cancelled, failed, abandoned, or skipped native result
fails; an unselected skipped job passes. This job is covered by the existing
`CI gate`/`CI push gate` rollups rather than a dynamic required matrix label. The
manual `full_build=true, cross_os_full=true` path remains broad validation, not a
substitute for this focused required PR gate.

## Interaction with branch protection

Skipping an unselected conditional gate is safe. The `ci-gate` job runs
`if: always()` and treats an unselected dependency result of `skipped` as passing.
VOS-D199 is the explicit exception: if its selector is true, its native job must
succeed, and a skipped result is an error. The selected-state check must be based
on the same validated `ci_jobs` result that selected the job, not on a runner or
matrix side effect.

```bash
case "$r" in
  success|skipped) ;;
  *) echo "::error::a required job did not pass (result: $r)"; fail=1 ;;
esac
```

`CI gate` remains the single required pull-request context, so no branch
protection settings change. An unselected gated job may skip; a selected D199
job may not.

## Relationship to the existing acceptance scripts

Six scripts under `code/scripts/` (`venture_windows_ci_acceptance.py` and five
`mosaic_*_ci_acceptance.py`) already implement this pattern by hand, each with a
hardcoded package set and its own unit tests. They are the prior art this
registry generalizes.

They are intentionally left in place for now. Their tests assert on literal
`ci.yml` substrings, so folding them in is a mechanical but wide change that
belongs in its own pull request rather than riding along with a performance fix.

## Adding a job

### SafeX Rust full qualification

Issue #21210 registers `safex-rust-qualification` as a job-scoped gate for
`rust/regex-engine`. Its explicit path list includes the checked-engine package,
Cargo manifests and ancestor Cargo configuration, Rust toolchain authority,
independent source fixture and normative SafeX specifications, qualification
verifier and controls, and Go selector implementation. These non-package inputs
must remain explicit because they do not all map to a package. The selected job
runs the fixed full profile, including the explicit ignored Unicode target; the
existing `ci-gate` roll-up rejects any selected result other than success.
The profile verifier also closes over every tracked Rust source file under
`code/packages/rust/regex-engine/src`; it does not claim complete compiler-input
or subprocess-memory coverage.

### Rust compiled grammars: reconciled lanes

The VM-067 check regenerates the reconciled MacroOct and Nib `_grammar.rs`
artifacts and rejects a byte diff. Its registry entry covers both languages'
lexer/parser packages and canonical sources plus the Rust grammar-tools library
and CLI. The job is intentionally limited to confirmed clean artifacts; issue
#14202 tracks the other Rust grammars whose current output is stale. Widen this
one job after reconciling another lane instead of adding one queued job per
language.


1. Add the job to `.github/workflows/ci.yml` with `needs: detect` and
   `if: needs.detect.outputs.run_<job_id> == 'true'`.
2. Add its entry to `code/specs/data/ci-gates.json`, listing every package it
   runs and every non-package path it reads.
3. Add the job to `ci-gate`'s `needs:` list and its result loop.
4. `code/scripts/tests/test_ci_gate_registry.py` fails if steps 1 and 2
   disagree, so a gate name that does not match a job — or a gated job with no
   registry entry — cannot merge.

