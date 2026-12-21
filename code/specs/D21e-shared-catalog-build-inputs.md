# D21e — Track the shared snapshot catalog in existing build-input machinery

Work item #22037 under #22032, stacked on reviewed D21d head
74a0e5c9e6aca6948a9d658eab62bf1fb59e4f28. Commit before tests, Go source or
boundary/projection edits. This records exact build/test inputs; it grants no
runtime capability, activates no guard/issuer or F13 and authenticates no source.

## 1. Two fixed public inputs, one existing consumer

The only added cross-package inputs are these exact repository-relative files:

- `code/specs/schemas/capability_operations.schema.json`
- `code/specs/schemas/capability_operations.v1.json`

Only `typescript/capability-ts-generator` consumes them in this slice. Its
reusable core still takes explicit bytes and imports no host module. Add one
explicit trusted test boundary that reads those fixed public paths relative to
its own compiled test location, converts ordinary file bytes to owned native
Uint8Array values and runs the existing strict bounded reader/admission/type
emitter. Do not expose a path/provider option in the library.

The actual catalog must admit through the compiled receiver and produce the
expected types-only/unevaluated artifact, including exact drift correspondence.
The actual schema must parse strictly and its reviewed closed constants,
ordered methods and numeric ceilings must correspond to that catalog/profile.
These are syntax/correspondence checks, not a generic JSON Schema executor.
Keep separate Draft2020-12 validation with the existing Python tooling and
unchanged shared-manifest compatibility checks. Do not add runtime dependencies,
a JavaScript schema-evaluation backend or an authored passing receipt.

Add the third explicit test file to the two existing npm test commands. Do not
change the package/required manifest, compiler configuration, dev lock identities,
core/catalog/formatter/byte/JSON behavior or existing original test files. No new
TypeScript project/count/source-base dependency is introduced.

## 2. Primary Go selection, cache and graph paths

Use the existing `repositoryInputConsumer` table, exact literal match predicate
and `repositoryInputsForPackage` fallback hash dispatcher. Add one row for the
exact discovered TypeScript package name, declaring the same two exact paths.
Return owned path slices; do not introduce a mutable global backend or expose
an alias that can rewrite another consumer's input list.

Do not normalize/clean paths, glob a schema directory or broaden prefix matching.
The exact raw Git path selects the consumer even if the file was deleted or
renamed away; the old path remains an input. Lookalike versions, extensions,
nested copies, backslashes, directories and sibling schema files do not select
it. Respect language filtering and fail if the selected consumer is absent from
discovery. Use existing prerequisites-without-dependents expansion. The existing
row's paths must reach fallback cache and Kiln graph/plan exports through their
established consumers; no second executor, store or evidence authority.

Hash controls use only an owned t.TempDir tree with both inputs created before
the baseline, never mutate the real repository's shared files. Test independent
same-length byte changes/restoration, missing inputs and file/directory
substitution according to the existing hasher's fixed refusal behavior. Use
established library hashing only for functional cache correspondence, not any
cryptographic weakness/hardness research. Test exact paths, selection/filtering,
missing consumer, unrelated package/no dependent expansion, fresh path slices
and exported input visibility using existing public helpers.

## 3. Existing model and generated projections

Hand-add exactly one UTF-8 ordered boundary row with id
`repository-typescript-snapshot-catalog-inputs`, origin `repository`, exact root
`code/packages/typescript/capability-ts-generator`, no descendant/excluded roots,
and the two ordered `cross_package_exact` inputs above. Reuse the existing owner
identifier; do not change schema/language source-input registry/other scopes or
input roles. This is build-source authorization, never filesystem runtime grant.

Run the existing `build_tool_conformance.py sync-boundary` tool, then its --check
mode. Retain every unrelated boundary and let the tool derive exact counts,
digest pins/cases and C#/Swift projections rather than hand rewriting source
registry embeds or stale result rows. Inspect all changed paths and generated
content. Add focused model/case controls using the established format; do not
change runner policy limits or patch module/global values to hit branches.
Use exact regenerated counts, not a guessed increment. Preserve historical
narrative digests the sync tool deliberately excludes.

## 4. Verification and scope

The short /usr/bin/go name was not the language compiler: its failed version
probe is recorded in a lesson. Select the existing verified development compiler
`/workspace/.tools/go/bin/go` (go1.26.1), without replacing the shared command or
installing another Go toolchain. Go tests use -count=1 because outside-package input changes
are not reliably tracked by Go's test-result cache. Run production go build as
well as focused tests so test-only helpers cannot mask source errors. A dry-run
or metadata-only CLI smoke must not execute any package BUILD.

Run focused Go selection/cache/export/consumer-coverage tests and relevant
hasher/plan/graphdiff/discovery conformance checks; full source-boundary Python
contracts, corpus validation and sync idempotence; current TypeScript strict
build/all old/new tests/coverage; standard schema/metadata/policy/lint/docs/
lessons/whitespace and owned-delta proofs. Check available C#/Swift tools before
claiming their projection conformance ran; unexercised lanes remain explicit,
not passed. Do not run Rust/native candidate builds, compiler producers,
containers, registry/key/account or enrollment operations.

Record meaningful failures/new work in lessons/issues, obtain independent
exact-head review and verify a private local bundle. Keep the borrowed checkout
clean/restored after shelving and never delete its physical directory. Two
queued main PRs, dependency-ready delivery priorities, fresh-main checks/review
and a free slot still precede pushing. Full source/origin/static effects/live
runtime/guard/issuer/adapter/artifact/CI freshness and F13 remain separate open
obligations; these source-input/cache controls qualify no package for release.

The trusted Node test-input helper checks regular-file identity/size before
reading, caps acquisition at16KiB+1 into an owned buffer, checks the same file
identity/size/time afterward, and uses final-component no-follow where the
platform exposes it. It closes its own descriptor and reports fixed failures.
These are cooperative test-checkout checks, not atomic ancestor resolution or
immutable-source/native confinement proof. Do not silently promote them to a
qualified snapshot provider; source freezing/origin and hostile adapters remain
separate blockers. Go mutation/cache tests use only their owned temporary root.

The full existing Go hasher suite requires a genuine PowerShell runtime for its
registry-generator round trip. Its absence on PATH caused a prerequisite
failure, not a hasher pass. For development testing only, acquire official
PowerShell7.7.1 linux-x64 from the observed PowerShell/PowerShell v7.7.1 release
asset into a private task tools directory. Verify the bounded76,891,659-byte
archive against the release asset SHA-256
`a65a8c81e51dbc4d4f492c737b0a0c635444107748bfb470b04819932dde79eb`,
reject unsafe/link/special archive entries and excessive expanded sizes before
extraction, select the existing Go/private PowerShell tools only in the child
build environment, disable SDK telemetry and use NoProfile. Replace no system
command or global setting. Record the observed runtime identity; download
correspondence is not authenticated or qualified toolchain provenance. This
development prerequisite does not adopt a KILN/Rust SDK/native producer or
qualify any package. C#/Swift remain unexercised locally while their runtimes
are absent; do not substitute a different generator or weaken/skip the test.

## Fresh-main delivery contract

Deliver work item #22037 from actual main
6ee8007c56a23ffa42cbc2826f8c3b78ba8aea7c. The original specification above
remains normative; the original feature shelf is a reference, not generated
output to copy onto main. Preserve the current version 0.2 generator core,
existing two tests, lock/dev identities and all unrelated main changes.

Commit focused tests first. Integrate the single existing Go consumer row and
exact predicate/owned fallback paths without replacing the current dispatch
table. Add exactly the two stated foreign inputs to one new boundary and run
the existing sync tool and native registry generators for this checkout. Derive
counts and pins rather than importing stale projections. Preserve current
native changelog prefixes and append a new truncated-digest narrative. No
historical-pin exemption or policy change is part of this delivery.

Verify fresh uncached Go tests/vet/build and metadata-only CLI, existing and
new TypeScript tests and coverage, model/schema/corpus/sync, Python contracts,
policy, Ruff, docs and lessons. Report C#/Swift lanes as unexercised when their
runtimes are absent. Independent exact-head security review precedes a normal
push and protected squash auto-merge; actual expected-head merge and native
gates must be observed before archiving and cleaning the owned checkout.

## Delivery observations before main refresh

On the initial delivery base the existing generator core, configs, lock,
manifest and original two tests are byte-exact. Exactly one boundary was added;
all other model rows and the language registry remain exact. The existing sync
tool and native PowerShell generators derived 48 boundaries, 64 inputs, 514
scopes and 536 source authorizations, digest dcb3f872... . Native changelog
prefixes remain exact; no history exception or synchronizer change was needed.

Fresh checks passed: all five new Go test groups after their observed failing
pre-implementation controls; full uncached Go main/graphdiff/hasher/plan/
discovery suites, vet and production build. A stale current-main native-reader
case inventory was corrected from 14 to 15; reader policy stayed unchanged.
All twelve Node groups pass with zero skips and 100% line/function and 99.06%
branch coverage. Python runner 107, sync 45, schema 29 and taxonomy 12 tests
pass. Corpus 210 is structurally valid/not-run, with zero execution cases,
zero conformance runs and zero ready adapters. Actual catalog/schema Draft2020-12
validation and nine-file scoped TypeScript policy pass. C#/Swift executables
are absent, so no native-lane execution is claimed.

The normal main refresh at b0392c5e0d4ec59c641cb1c31a133db46fcc4771 includes
main9a6a8dad022f681645534129be1f7e1741be5058, including the existing Git
invocation hardening. All 13 incoming paths remain exact. Fresh uncached main,
graphdiff, hasher, plan, discovery, gitdiff and gitexec suites, vet and production
build pass. Three changed Go files also have zero scoped policy findings.

The current production metadata-only CLI exits zero with empty stderr. Its
plan contains 6,458 packages and 47 affected entries including the generator:
the whole PR also changes the shared model/corpus, so existing independent
native-reader selection and prerequisites intentionally join that set. This
is distinct from the focused catalog-only fixture, which proves prerequisites
without dependents. No package build commands ran. The three development SDK
package versions match the existing lock; their presence is not qualification.

## Current-head native corpus repair contract

Linux CI job156371032163/run50676002688 at reviewed
5e4d9cc3679837390775d8f912215a96bcf3e8e9 ran165 C# tests:164 passed and
EveryNeutralSourceCollectionFixtureUsesTheProductionSelector failed before
its case loop because its count pin was25 while the actual corpus has26.
Count the real7local+15repository+4shared cases. Update exactly the C# and F#
source-collection count pins to26 and add the D21e filename to Swift's existing
repository fixture arguments. Preserve every existing case/test/selector and
production bound, generated pin/projection, registry and grant.

Refresh main normally and retain all incoming paths, including unrelated Rust
work and upstream policy changes, without executing or editing them. Verify
native inventories structurally against the current corpus, existing Python
runner/sync/corpus and relevant uncached Go reader-selection controls. .NET/
Swift remain unavailable locally; structural checks do not replace fresh
platform CI. Batch the complete test fix and changelogs, repeat independent
exact-head review, re-read PR head/state and push normally once. Never cancel
unrelated/pending native runs or bypass protections. #22074 tracks an earlier
metadata drift detector; do not expand this repair into a new analyzer.

Repair observations: fresh main5d2f8fe3cae322830182f488b9ea2dd828356443
merged normally at a1eb36b730ad1f106412318ac2a2c77461a984b2; all40 incoming
blobs/modes/deletion retained exactly. Corpus/sync remain210valid/not-run,
48boundaries64inputs and the same derived digest.107Python runner tests and
uncached focused Go catalog/source-fixture controls pass. Structural checks
confirm C#/F#26 and Swift's complete15-case repository set. The three native
files retain exactly two unchanged legacyCS1 environment-mutation findings,
with zero new findings and no allowance changes. Docs/3021lessons/whitespace
pass; actual new-head .NET/Swift execution remains pending native CI.

## Positive native-candidate domain repair before fixture change

Current ae6401e077258c44f1980e0cb7f344dab8e49230 Linux job156385269562
reaches the new corpus case after the count fix and rejects its outside-code
lookalike at C# ValidateCandidate/SourceHashing.cs:994. That receiver deliberately
validates code/ repository candidates before eligibility, with only its existing
declared root Cargo-config exception. This is a fixture premise error, not
permission to broaden a production validator.

Change only that new case's inert excluded path from nested/code/specs/... to
code/nested/code/specs/..., preserving all other candidate/body/expected/limit
bytes and the boundary pin. Keep the Go raw-Git selector's independent
nested/code/... negative unchanged: its raw-path input domain is different.
No production behavior, count, metadata policy, source authorization or runtime
grant changes. Verify all positive fixture paths against existing native domain,
rerun affected model/Go controls, and repeat exact-head independent review before
one normal push. .NET/Swift still need actual fresh native CI. #22076 tracks
common positive-case domain validation separately from #22074 inventories.

The repair changes exactly one inert candidate path; all six candidates are
now inside the existing code/ positive-input domain, expected selected files
and every other fixture byte stay unchanged. Production C#/Swift validators/
embeds and the Go outside-prefix negative are exact previous approved bytes.
Fresh107Python runner and uncached focused Go controls, corpus210/sync,
docs3023lessons and whitespace pass. Native success on this new head is still
unverified and must come from fresh required CI.
