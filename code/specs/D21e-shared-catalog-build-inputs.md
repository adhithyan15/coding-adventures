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

## 5. Fresh-main integration before further D21 runtime work

Under #22037, refresh the reviewed combined D21 stack against observed main
9365204b01ab68477e658b707b796381f1b770de. Its Python bootstrap migration
removes code/packages/python/device-simulator from the established Python
repository-input boundary. Preserve that removal and every other upstream
scope, source/test/config/workflow change. The D21 catalog contributes only
its already specified exact2-file consumer row; no new authorization is added.

Commit this integration contract before merging/regenerating. Normal merge,
never history rewrite. Resolve generated digest/count/projection conflicts
from the combined boundary through the unchanged established sync-boundary
tool, using current upstream derivative source as the baseline when necessary.
Keep the authored TypeScript row/case and actual210-case inventory; preserve
upstream unrelated test bodies. Inspect and prove every changed non-derived
blob/mode and every exact regeneration rather than choosing a whole stale side
or guessing the resulting digest/counts. Verify idempotent sync --check.

Reuse existing source/CAS/selector machinery. Run relevant full Python model/
corpus checks, Go exact-selector/fallback/graph/plan/hasher checks and fresh
metadata-only CLI export, both existing Node packages' strict builds/tests/
coverage, inventory/schema/policy/lint/docs/lessons/owned-delta controls. Reuse
only the verified private development Go/PowerShell and pinned Node tools;
select toolchain PATH/telemetry only in the explicit child environment. Do not
install C#/Swift merely to claim a native result; unavailable native lanes and
corpus not-run/zero-execution remain explicit. No Rust/native candidate/LLVM/
Docker, signing/key/account or registry action. No source-origin/qualified-TCB
premise or current issuer/context/guard behavior changes in this integration.

Obtain independent exact-head review and verify a new private bundle before
continuing #22043. Earlier reviewed bundles remain historical evidence of their
own heads, not current-main integration approval. Keep two main PR slots and
active actual-merge/failure/conflict priorities under #21158. Restore the
borrowed physical checkout after shelving; never delete it.
