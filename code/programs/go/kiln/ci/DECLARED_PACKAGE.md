# One declared-package experiment

KILN07/KILN08 builds real `go/bitset` source through the native `kiln build --check`
executor. It is an opt-in experiment; ordinary CI still uses the existing
BUILD and BUILD_windows. The package's JSON changelog shards are the only
committed build description for this experiment. Each shard has a human
`note`, exact source hashes and predecessor links, and optionally a recipe
change. Nobody checks in the generated BUILD, graph, CAS store or snapshot.

## Stages

| Stage | Input | Output |
| --- | --- | --- |
| Decode/replay (`change_shards.py`) | Versioned immutable JSON shards | Current per-key facts; ambiguous history is an error |
| Source capture | Glob selectors and actual package files | Verified path/mode/content manifest |
| Go adapter (`declared_package.py`) | Facts and a digest-pinned Go archive | Explicit SDK closure, tools and action graph |
| Reusable CAS brick (`python/content_addressable_storage`) | Exact bytes or canonical graph objects | Stable SHA-256 addresses; existing objects are verified |
| Native executor | Generated BUILD and pinned static tools | Isolated build → mandatory test → output-digest receipt |
| Portable output ingestion (`output_results.py`) | Explicit byte source, hash provider and CAS ports | Verified output objects, followed by a finalized result record |

Replay and action identity are pure, language-neutral operations. A renderer,
document compiler or other language adapter can supply the same explicit
input/tool/action contracts; the core need not know its source extensions.
The Go adapter is selected directly for this pilot. Dynamic plugin loading,
graph scheduling and remote cache services are not implemented.

The content store is the existing standalone Python package's CAS02 API, not
storage code owned by Kiln. The application binds a SHA-256 provider and an
explicit, context-managed `FileBackend`; the reusable core accepts a narrow
backend interface and has no build, change-shard, language or Git policy.
Other consumers can use its public `MemoryBackend` or bind their own backend
without importing Kiln. The component's recursive Python-source glob and
capability manifest are stored as objects. Their canonical relative-path to
digest index is one action-stage identity, so adding or changing a helper
invalidates actions without editing a central file roster. The legacy source
is conservatively keyed even though the selected CAS02 API does not import it.
The owned `ci/**/*.py` source closure is indexed similarly, so new adapter
helpers become provenance inputs without a central filename registry.

## Record and inspect

From the repository root:

```sh
python3 code/programs/go/kiln/ci/declared_package.py record \
  --repo . --note "Explain this change"
python3 code/programs/go/kiln/ci/declared_package.py plan --repo .
python3 code/programs/go/kiln/ci/declared_package.py compact --repo .
```

`record` calculates hashes automatically and creates a new JSON shard only
when build facts changed. It never rewrites old shards. Use the existing
CHANGELOG.md for narrative-only release notes. `plan` emits the package recipe
with current source inputs; `build` expands it with the exact SDK source
closure. `compact` emits a sorted current-state snapshot including per-key
heads and the represented history digest. The snapshot is derived data: it
does not bypass replay validation or authorize deleting source history yet.

When branches independently change different files, their shards commute.
When they change the same file, normal replay refuses until the developer
reconciles the source and runs `record --resolve`. Recipe conflicts also
require the chosen recipe via `--recipe FILE`. Never resolve by timestamps,
filename order, deleting history or editing hashes by hand.

## Describe a supplied checkpoint

The additive pure `change_shards.checkpoint` API takes an exact built-in dict
of logical shard names to exact immutable bytes, an exact package string and
two explicit positive-integer output budgets:

```python
descriptor_bytes, snapshot_bytes = checkpoint(
    shards, package,
    max_snapshot_bytes=snapshot_budget,
    max_descriptor_bytes=descriptor_budget,
)
```

Here all inputs and budgets are caller-supplied values, not filesystem paths
or implicit services. The caller acquires bounded bytes and keeps its dict
stable during the call. The helper admits/captures entries once, performs full
existing replay, and returns a canonical `kiln-change-checkpoint/1` descriptor
plus byte-identical existing `compact` output. The descriptor lists every
supplied shard's sorted name, size and SHA-256 and the snapshot's exact size
and SHA-256. Notes and formatting affect provenance through exact shard bytes.

Both complete-output budgets, including LF, are checked through standard JSON
serializer counting before complete snapshot allocation. Per-token/sorting
allocations, replay objects and identity-encoding scratch remain outside these
output budgets; they do not cap peak memory. A failure returns no result pair.
The inventory is complete only for the supplied dict, not every possible Git
branch or project history. Preserve every original shard and keep generated
bytes uncommitted. No writer, loader, CAS transfer, ancestry shortcut or cache
permission is added. The existing `compact` command and generated build
manifest are unchanged. See [KILN12](../../../../specs/KILN12-change-checkpoint-descriptor.md)
for exact input types, bounds, byte rules and authority limits.

## Execute

Use Linux/amd64 with KILN05's required namespace/sandbox support, a static Kiln
binary, and the official `go1.26.1.linux-amd64.tar.gz` archive. The adapter
checks archive SHA-256
`031f088e5d955bab8657ede27ad4e3bc5b7c1ba281f05f245bcc304f327c987a`.
It does not download dependencies. The archive's compiler, assembler, linker,
coverage, vet and Go binaries become caller-pinned tools; only the required
SDK source files and includes become action inputs.

The application selects `code/packages/python/content_addressable_storage/src`
explicitly from its own repository location. Before import, it refuses static
source aliases and foreign cached namespace entries, puts the selected source
first, and checks the top-level package spec without importing a foreign parent.
It then validates the public classes' defining modules and loaded namespace
against the owned source package. Private module filenames are not a Kiln API.
The new CAS profile has no SHA-1 dependency at import time, so this command
needs no package installation or ambient `PYTHONPATH`. Legacy CAS tests retain
their separate leaf-to-root dependency setup. The store's root is created by
the application; the library never invents a filesystem root or default backend.

```sh
(cd code/programs/go/kiln && CGO_ENABLED=0 GOTOOLCHAIN=local \
  /absolute/path/go/bin/go build -trimpath -o /tmp/kiln .)
python3 code/programs/go/kiln/ci/declared_package.py build \
  --repo . --sdk-archive /absolute/path/go1.26.1.linux-amd64.tar.gz \
  --kiln /absolute/path/kiln --output /absolute/path/new-private-run
```

The output directory must be new and outside the checkout. It retains the
generated source tree/BUILD, manifest.json, graph.json, snapshot.json, CAS,
tools and raw native stdout/stderr with an execution record. Successful runs
also retain native ordinal exports and `products.json`. Failed native
builds remain failures; there is no unsandboxed fallback. Temporary SDK
extraction is removed after preparation. Use a new destination for each run.

The product is `bitset.test`, compiled with coverage and run verbosely without
test-result reuse. The adapter explicitly requests KILN08's native delivery
into its new `exports` directory. Native Kiln retains the original verified
build output, tests a separate copy, completes quiescence and workspace cleanup,
then delivers `000000.blob` followed by the unchanged v1 receipt. Test mutations
do not alter the original delivered product. Direct native invocations without
`--export-dir` retain the original disposable KILN05 behavior.

The selected host reader admits the exact bounded ordinal file set. The pure
consumer takes only logical names, byte-source, hash-provider and CAS interfaces;
memory or consumer-defined file-like backends need no native filesystem import.
Native exit zero, complete receipt admission, actual-byte hashing, CAS insertion
and independent CAS readback all precede result publication. `products.json`
uses `kiln-pilot-products/2` and binds graph provenance, the exact native receipt
digest and the output identities with `output_blobs_available: true`. Its
canonical bytes are also available in CAS. A private completed temporary is
published with an exclusive atomic no-replace operation; precommit failure
leaves no finalized result. Partial transport or unreferenced CAS objects are
not success. No fsync/crash durability is promised.

Inspect recovered bytes at `cas/sha256/<output-sha256>` using the validated
product record. This establishes byte availability; it does not implement
output restoration, an action index, cache hits, execution skipping or consumer
cutoffs. A graph association is trusted application provenance; the native
receipt does not attest an input/action key. See
[KILN08](../../../../specs/KILN08-verified-output-cas.md) for the exact contract.

Host-side preparation assumes a trusted developer checkout. It does not
replace native admission checks or claim protection against a hostile host
mutating directories concurrently. No consumer cutoff, Warrant evidence,
cross-platform migration or CI speedup is claimed.

Host translation assumes stable trusted source and an ordinary cooperative
Python import runtime. The host-stage source IDs declare which source bytes
were captured; they are not certificates of exact executed Python bytecode.
Same-origin preloaded modules or `.pyc` caches may exist. The origin checks do
not sandbox malicious import hooks or provide a hot-reload mechanism. No host
translator cache hit, dependency cutoff or reuse decision may be justified by
these source IDs alone. Caching translator outputs will require a separately
specified frozen-source, pinned-runtime execution profile. Native actions still
receive the actual generated literal recipe and verified source/tool bytes.

## Check the pilot

The `Kiln declared-package pilot` workflow runs on relevant pull requests and
by manual dispatch. It uses one Ubuntu 24.04 job, the existing namespace
prerequisite, pinned actions, and the exact Go SDK archive. It is independent
of the existing aggregate required gate.

Hosted acceptance requires both a successful native build of the unchanged
package and an intentional failing test in a disposable package copy. The
negative copy receives its own recorded change shard before generation. Its
failure must reach native test step 1; a preparation error, build error or
timeout does not satisfy the negative control. Positive acceptance independently
reads the product and record back from CAS and compares actual bytes with native
exports and receipt digests. Failed tests must leave no export payload or
finalized products file.

The workflow retains manifests, graph/snapshot documents, raw native streams,
execution journals, the small product record and command logs for seven days.
It does not upload source
trees, SDK tools or CAS blobs. A locally successful unconfined diagnostic is
not a substitute for the hosted native result.

```sh
python3 -m unittest discover -s code/scripts/tests -p test_kiln_declared_package.py
python3 -m unittest discover -s code/scripts/tests -p test_kiln_output_results.py
test -f code/scripts/tests/test_kiln_change_checkpoint.py
python3 -m unittest discover -s code/scripts/tests -p test_kiln_change_checkpoint.py
cd code/programs/go/kiln
go test -count=1 -cover ./testdata/declared-package-tool
go vet ./testdata/declared-package-tool
```
