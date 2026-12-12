# KILN08 — Verified declared outputs in the reusable CAS

## Scope

This increment extends [KILN07](KILN07-changelog-package-pilot.md) with actual
declared output bytes. The native executor transports verified products; the
selected Python application inserts those opaque bytes into the existing
[CAS02](CAS02-reusable-verified-object-store.md) brick. Neither acquires the
other's policy. No generated BUILD, graph, output bundle, CAS data or result
record is committed.

This is output availability, not an action cache. It authorizes no execution
skip, output restore, consumer cutoff, interface compatibility claim, remote
transport, durability, garbage collection or Warrant verification. Ordinary CI
remains authoritative. Host-stage source IDs retain KILN07's provenance limits.

## Native execution boundary

The optional command-line extension is:

```text
kiln build --check --root DIR --package REL \
  [--tool NAME=SHA256@ABSFILE ...] [--export-dir ABS]
```

Without `--export-dir`, command behavior and the exact `kiln.native-run.v1`
receipt remain unchanged. Delivery does not relax admission, static-tool
restrictions, sandbox policy, mandatory tests, descendant quiescence,
cancellation or cleanup requirements.

Retain the exact bounded byte strings already collected after the build phase
and copied into the fresh test workspace. Tests may modify or delete their
copies; those mutations never change the original products or their receipt
identities. Do not recollect the writable test workspace or reopen an output
by host path to reconstruct a delivered product.

The native limits remain: 256 declared outputs, 256 UTF-8 bytes per output
path, 16 MiB per file and 64 MiB aggregate output bytes. Empty regular files
and an empty declared output set are valid. Domain adapters may impose stricter
requirements separately. Only declared regular-file outputs are products;
scratch, undeclared files, directories, links and special files are excluded.

## Injected delivery and selected native transport

The narrow caller-supplied sink receives a logical name, size, SHA-256 digest
and bounded byte reader for each product. Its abstract contract requires no
filesystem path or descriptor. Native transport is an explicit implementation,
not a default provider or service locator. Go adds no second CAS, object-store
layout or storage policy.

`--export-dir` selects a caller-created, initially empty real directory at an
absolute path. A named command-line native adapter admits it before tool entry,
walks without following symbolic links in any component, and holds its directory
identity for descriptor-relative access. Refuse overlap with the source tree,
private execution/control/tool roots or any action-visible root. The adapter
creates no implicit ancestors. Held descriptors are close-on-exec, never
inherited by action tools and never mounted into their sandbox. Admission and
emptiness checks are bounded; unsupported host behavior refuses.

The unchanged receipt's canonically sorted `outputs` array is the sole
transport index. Output at index `i` is delivered as the flat basename
`%06d.blob`, beginning with `000000.blob`; at most `000255.blob` is needed.
Logical output names never become host file paths. There is no companion index
or additional receipt protocol. An empty output set creates no files. Each
ordinal contains exactly the original bytes and is created exclusively, with
no replacement, no-follow access and owner-only permissions.

The publication sequence is normative:

1. Complete mandatory tests and positively confirm descendant quiescence.
2. Successfully clean up private native workspaces while retaining the bounded
   original output bytes.
3. Encode the bounded existing receipt privately.
4. Perform the existing serialized `control.commitPublication()` cancellation
   and deadline decision.
5. Deliver retained original products through the selected sink.
6. Perform the existing single stdout receipt write.

Accepted precommit cancellation, timeout, test, output, quiescence or cleanup
failure delivers no payload and publishes no receipt. After commit, late
signals retain KILN05's publication semantics: commit authorizes export then
receipt delivery, not a guarantee that either I/O operation succeeds. The first
sink, write, short-write or close failure stops delivery, exits nonzero and
publishes no success receipt. Do not retry, overwrite existing entries or delete
arbitrary caller files. Export or receipt failure may leave bounded caller-owned
partial files, including a complete bundle or a receipt prefix. Those bytes are
unusable as a result without admission below. Filesystem writes have no hard
completion-time guarantee. A delivered bundle alone is not execution success.

## Portable CAS ingestion

The pure module `ci/output_results.py` defines this consumer-owned surface,
using public CAS02 `Digest` and `HashAlgorithm` value types:

```text
ExpectedOutput(name: str, size: int, digest: Digest)       # immutable
StoredOutput(name: str, size: int, digest: Digest)         # immutable
OutputLimits(max_outputs, max_name_bytes, max_output_bytes, max_total_bytes)

OutputSource.read(logical_name: str, max_bytes: int) -> bytes
BlobCAS.put(data: bytes) -> Digest
BlobCAS.get(address: Digest) -> bytes

store_outputs(expected, source, cas, algorithm: HashAlgorithm,
              limits: OutputLimits) -> tuple[StoredOutput, ...]
```

All limits are explicit exact nonnegative integers; booleans are invalid.
Validate complete expected metadata and collaborator surfaces before any
source, hashing-provider or CAS operation: bounded count, unique nonempty
UTF-8-encodable string names within `max_name_bytes`, exact nonnegative integer
sizes within per-output and aggregate limits, and digests matching the injected
algorithm's name and length. Bound collection of supplied records before
retaining more than the allowed count. Names are opaque identifiers: slashes
or `..` confer no filesystem meaning. Native path admission remains the native
adapter's responsibility. Return immutable rows sorted by name.

For each admitted record, call the source with its logical name and an explicit
byte bound. Require exact immutable `bytes`, exact declared size and a digest
computed by the injected `HashAlgorithm` equal to the expected identity. Reuse
CAS02's provider validation rather than invent a digest format. Require
`cas.put` to return that exact `Digest`, then independently `cas.get` it.
Readback must be exact immutable bytes equal to the original and independently
hash to the expected identity. Native integration explicitly selects SHA-256;
the reusable operation chooses neither algorithm nor backend. An empty expected
set makes no source, hash or CAS calls and returns `()`; empty product bytes
need no placeholder object.

`OutputResultError(ValueError)` carries `kind` and optional logical `name`,
without payload bytes. Kinds are `invalid_metadata`, `source_missing`,
`source_failure`, `content_mismatch`, `cas_failure`, `cas_identity` and
`readback_mismatch`. Preserve underlying provider exceptions as causes. Return
a successful tuple only after every record passes; no partial successful
return is available. Sources and stores are explicitly bound collaborators,
not sandboxed or inherently trustworthy implementations. Memory and
consumer-defined file-like providers must work without importing or initializing
a native filesystem adapter.

## Selected application admission and result publication

First require native exit zero and a complete valid v1 receipt with the expected
package, target, phase counts, tools and declared output set. Require canonical
output ordering, exact integer nonnegative sizes, canonical SHA-256 digests and
native limits. The bitset profile additionally requires its one nonempty
`bitset.test` executable product.

The named Python transport adapter admits a real held export directory,
enumerates at most the expected ordinal count plus one to refuse extra entries,
and requires the exact flat regular-file ordinal set. Reject links, special
files, missing or extra entries, unstable identity, incorrect size and limits.
Read bounded bytes without following links under that held root. Establish an
exact bijection between declared names, receipt rows and ordinal files before
constructing `OutputSource`. The generic source protocol deliberately offers
no directory enumeration or host path access.

Only after native exit zero, full receipt admission and every product's CAS
readback may the application finalize a usable result. Receipt text observed
before exit is insufficient. The native receipt does not attest an action key
or input graph; their association is the trusted application's provenance,
not independent evidence authorizing a cache hit or dependency cutoff.

The application writes canonical `products.json` and stores those same canonical
bytes as a CAS object. Its closed schema is `kiln-pilot-products/2`, with `graph`
(the lowercase SHA-256 graph identity), `native_receipt_sha256` (SHA-256 of the
complete exact stdout receipt bytes), `outputs` (the validated sorted v1 output
rows), and `output_blobs_available` (exactly `true`). Each output's `sha256`
addresses its actual bytes in the selected SHA-256 CAS. Insert and read-verify
the record before publishing the finalized products file. A failed native run,
failed ingestion or failed record verification publishes no usable result.
Write and close a private temporary completely before an exclusive atomic
no-replace namespace publication as `products.json` in the owned run directory.
Any precommit write, close or verification failure leaves no finalized file;
an existing result is never overwritten. Successful namespace publication is
the commit point. Subsequent auxiliary cleanup of owned temporary state must
not relabel that valid result as an aborted transaction. No rollback after
commit, fsync durability or crash acknowledgement is promised.
The record is local and uncommitted; no action-index lookup, execution bypass
or restore is introduced.

CAS remains unaware of actions, languages, output names and native receipt
formats. The consumer owns serialization and result policy. Backend failure or
corrupt existing bytes never authorize overwrite or digest-only success.
Partial delivery/insertion can leave unreferenced immutable objects, but no
usable result or cache hit. No rollback, transaction, fsync durability or crash
recovery guarantee is added. A result record's mere presence is not a future
trust root or permission to skip work.

## Capability boundary and qualification

Declare changed host effects using the existing capability schema. Reuse
suitable interfaces, attenuate bindings to exact resources and record the
manifest-to-interface generation gap. The manual sink, source and CAS protocols
are injected bridges, not generated enforcement or an OS sandbox. Named native
adapters own platform-specific admission, held no-follow handles, bounded reads,
exclusive writes and cleanup; portable logic receives no native path,
descriptor or unrestricted host service object.

Complete the existing secure CAS source binding before importing
`output_results`, since it imports public CAS types. Capture the owned
`ci/**/*.py` source closure in a canonical relative-path/digest index instead
of adding a per-helper roster. New helper source changes must change declared
stage provenance. These source IDs still do not certify exact executed Python
bytecode or authorize translator-result reuse.

Portable tests cover memory and consumer-defined file-like providers; empty
products; immutable-byte ownership; metadata validation before provider calls;
digest/size tampering; corrupt existing objects; provider failures; and partial
insertion. Denying/recording providers check ambient I/O and unrequested calls.
Such tests qualify provider substitution, not an actual browser runtime.

Native tests preserve no-export behavior and exercise real build/test handoff,
mutation/deletion of test copies, directory/ordinal admission, link and special
file refusal, exclusive writes, transport and receipt failures, cleanup,
cancellation and bounds. Failure controls must confirm no precommit payload
and no finalized result. Hosted acceptance executes real bitset through native
Kiln, recovers every declared product from CAS, and compares bytes and receipt
digests. The deliberately failing package test remains a negative control.
Report unsupported local sandbox prerequisites as limitations rather than
substitute an unconfined build.
