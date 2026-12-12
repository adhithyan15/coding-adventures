# KILN07 — Build one real package from immutable change shards

## Scope

This opt-in Linux/amd64 pilot builds the real `code/packages/go/bitset` package
through the existing KILN05 `kiln build --check` executor. Existing package
BUILD and BUILD_windows files remain authoritative for ordinary CI. The pilot
does not claim migration, cross-host execution, caching, interface cutoffs or
Warrant verification. No generated Kiln BUILD, plan, hash registry, SDK closure
or execution receipt is committed.

The architecture is a staged pipeline: JSON decode → generic per-key
replay → a domain adapter → explicit action graph → content-addressed objects
→ execution. The replay/CAS/action-identity layer contains no Go, package-name
or toolchain knowledge. The bitset Go adapter is the first selected domain
adapter. Stages have versioned data contracts; their implementation digests
are explicit action inputs. Future languages and non-language workflows should
provide adapters at this boundary, rather than add language dispatch to the
content store or graph reducer.

## Authored history, generated present state

The package's immutable JSON changelog shards are the build description.
Each shard includes a human-readable `note`. Existing ordinary Markdown
changelog entries remain readable release history and need no conversion.
A recording command writes a new JSON shard and calculates hashes; people do
not maintain a second manifest or calculate hashes manually.

The object has the closed fields `schema` (`kiln-change/1`), `package`
(`go/bitset`), `note` (nonempty explanatory text) and `changes` (a nonempty
array). Each change has exactly `key`, `previous` and `value`. `key` is a
package-relative file path or `@recipe`. `previous` is an empty list for the
first change to that key, otherwise a sorted unique list of lowercase SHA-256
digests of canonical preceding change objects for that same key. Ordinarily
it contains one digest. A deliberate `record --resolve` joins all conflicting
tips, using the developer's current file bytes (or explicitly supplied recipe)
as the resolution. File values are null (deletion) or
`{ "sha256": HEX, "mode": 420 }`. Source modes are normalized to 0644 for
staging: readable owner-only checkout files are valid, executable/set-ID files
are refused. The recipe value declares `inputs` (flat package-relative glob
patterns), `outputs` (literal paths), `tools` (logical identifiers), `build`
and `test` (ordered arrays of literal argv arrays). Recipe deletion is not
allowed. The entire shard is named `kiln-<sha256>.json`, using its exact UTF-8
bytes. Editing an old shard is an error; corrections append a shard.

Canonical JSON uses sorted keys, compact separators, UTF-8 and no nonfinite
numbers. Duplicate/unknown fields, malformed paths, unsupported versions,
duplicate keys inside a shard, missing predecessors, cycles and multiple
unresolved tips for a key are errors. No timestamp, directory enumeration order or
last-writer-wins rule chooses the result. Disjoint keys commute; concurrent
changes to the same key require an explicit source/history reconciliation.
The note is not executable. Only the closed structured fields define build facts.

`@recipe` has its own chain, so a source edit does not edit shared recipe
metadata. After replay, glob expansion over the current package must equal the
live file keys and every selected file's mode and digest must match. Additions,
deletions, renames and unrecorded edits refuse generation until recorded. A
file update outside the declared selectors is refused. The initial recipe uses
`*.go`, `go.mod` and `required_capabilities.json`, declares one build product
`bitset.test`, and builds/runs that instrumented test executable. All package
tests and the existing verbose coverage behavior are retained.

## Compaction

`compact` produces a derived, uncommitted snapshot: sorted current values,
per-key predecessor heads and the digest of the represented immutable history.
It is analogous to an SSTable, not a journal that must be edited in place.
For the first pilot the snapshot is inspected/compared with full replay, not
trusted to bypass history validation. History deletion, durable snapshot trust,
atomic snapshot publication, recovery, garbage collection and incremental
filesystem hashing require separate specifications. Git remains the durable
store for authored change shards. A mutable WAL/database is unnecessary for this slice.

## Generation and execution

The command-line adapter reads a trusted developer checkout, validates/replays
the shards, and creates a new exclusive private destination outside that
checkout. It stages the exact verified source bytes and emits a `BUILD` from
the recipe. Validation and staging use the same captured source bytes. The
generated BUILD adds only the declared toolchain source closure to `inputs`.
The original checkout and its legacy BUILD_windows are not action-visible.
Neither old plans nor generated build products are sources of authority.

Go 1.26.1 Linux/amd64 is an explicit caller-provided SDK, verified against the
official archive SHA-256
`031f088e5d955bab8657ede27ad4e3bc5b7c1ba281f05f245bcc304f327c987a`.
Preparation does not download or execute package code. A clean-environment
`go list -cover -deps -test -json` over the frozen package determines standard-library
sources, transitive literal assembler includes and embeds. Coverage-generated
imports are part of discovery even though they are absent from ordinary builds. Nonstandard dependencies other than
the bitset package and its generated test packages are refused. The SDK source
closure is materialized and hashed as declared inputs; compiler, assembler,
linker, cover, vet and Go command binaries are exact caller-pinned static tools.
All toolchain selection inputs and SDK identity are retained in the generated
manifest. The archive must have its official digest and safe regular/directory
members; extraction never follows links or permits path escapes.

A small static pilot tool, built from reviewed repository source, assembles
these declared SDK pieces inside the work root and invokes Go with an explicit
environment: Linux/amd64, CGO disabled, workspace off, toolchain local, proxy
and checksum network disabled, fresh private caches and no user GOENV. No
host SDK, loader, libraries, shell or checkout is mounted into native actions.
The tool has only fixed `build` and `test` operations. The test binary is
transferred through KILN05's verified output path and run in the separate test
workspace. SDK/cache intermediates are disposable scratch, not published
products. Coverage is printed, as in the legacy BUILD; no coverage file is
published. KILN05's admission limits and required sandbox behavior are retained.

Every execution invokes the actual Kiln CLI and retains its raw stdout/stderr
and exit status. Sandbox unavailability, incomplete toolchain closure or a
nonzero child is a failure, never a successful fallback to an ambient host
build. The receipt's declared product digest must be present on success. The
original KILN07 profile keeps products disposable under KILN05. The separate
[KILN08](KILN08-verified-output-cas.md) amendment adds explicit native byte
delivery and verified CAS availability without authorizing cache reuse.
Host-side preparation remains a trusted development adapter, not a new
security boundary for hostile concurrent checkout mutation.

Host-stage implementation digests are declared source provenance, not
certificates of exact executed Python bytecode. This profile assumes stable
trusted host source and a cooperative Python import runtime; same-origin
preloads or `.pyc` caches can exist. Pre-import source binding prevents ordinary
ambient-package collisions, not malicious runtime hooks, and provides no
hot-reload guarantee. No host translator caching, reuse or cutoff is authorized
by those source digests. Before caching translator outputs, specify and qualify
frozen-source execution with a pinned runtime. Native actions consume the
actual generated literal recipe and verified staged source/tool bytes.

## Content-addressed graph

The generated directory contains an append-only local `cas/sha256/` store.
An object's address is SHA-256 of its exact bytes. Source files, SDK source
files, executable tools and canonical action/graph documents are objects.
Existing addresses are verified and never overwritten. Repeating an insert
of the same bytes has the same result. Paths and modes remain in action input
manifests: equal bytes at different paths are not equal action inputs.

Use the existing reusable content-addressable-storage package's additive
[CAS02](CAS02-reusable-verified-object-store.md) profile. Kiln chooses its
SHA-256 provider and explicitly binds the filesystem backend; the CAS brick
contains no Kiln, workflow, change-shard or Go policy. The selected brick's
implementation identities are explicit graph inputs and its source bytes are
CAS objects. The pilot adapter must not retain a duplicate object-store
implementation. Existing SHA-1 clients of the shared package remain compatible.
The selected CAS02 profile uses only its package code, the standard library and
the explicitly injected provider; it does not select the legacy SHA-1 facade.
Bind a conservative recursive `*.py` source glob under the selected CAS package
plus its capability declaration, and address a canonical relative-path-to-digest
index as a stage identity. Adding a component helper must change that identity
without editing a central per-file registry. Origin checks on imported API
modules complement this closure; they do not replace it. Inactive compatibility
source may be keyed conservatively without importing its legacy dependencies.

The adapter emits two versioned action nodes, compile and test, plus their
dependency edge. Action identity covers canonical argv, inputs, tool digests,
platform, recipe and selected stage/executor implementation identities. The
test node names the compile action's declared product. Execution adds the
actual output digest from the native receipt as a CAS record; KILN05 does not
export product bytes in its original profile, so KILN07 alone reports missing
output-blob storage. KILN08 separately defines byte delivery, ingestion and
read-verified product records; a digest-only receipt is never a reusable
artifact. No cache hit or cross-run product reuse is implemented. Incremental
hashing, durable CAS publication, graph mutation services, remote transport,
plugin loading and scheduling are subsequent work, not prerequisites for this
one adapter experiment.

## Acceptance

Pure reducer tests cover order-independent replay; disjoint branch edits;
same-key and recipe forks; missing/cyclic predecessors; additions, deletion,
rename and recreation; malformed/duplicate JSON; non-executable notes; shard tampering;
and snapshot equivalence. Adapter tests cover stale content/mode, glob additions
and removals, missing history, path/link refusals, exclusive staging and exact
generated recipe/input/output/argv correspondence. Real acceptance compiles and
runs the actual bitset tests through Kiln, retains the output digest and raw
result, and exercises a deliberately failing package test. A failed native
attempt is reported with its actual diagnostic and remaining gap, not called a
completed migration or replaced by an unconfined build.

## Future Warrant integration

Warrant may generate contract, hostile-input, source and certificate facts as
new typed shard entities. This profile grants none of them authority to skip
consumer work. Semantic contracts, compilation interfaces and implementation
products remain distinct future identities.
