# CAS02 — Reusable verified object-store brick

## Scope and compatibility

This additive profile extends the existing content-addressable-storage family
specified in [cas.md](cas.md). The initial implementation is in the existing
Python `content_addressable_storage` package. Its legacy SHA-1 facade,
LocalDiskStore, helpers, errors and existing language ports keep their original
contract. This profile does not claim parity for ports that have not adopted it.

The reusable brick knows opaque bytes, content addresses and a backend
interface. It knows nothing about Kiln, build actions, change shards, Git object
types, JSON serialization, source languages or toolchains. A Git-like consumer
may serialize its own `blob <length>\0<payload>` and store those opaque bytes.
Kiln chooses SHA-256 and stores its own serialized objects. Neither consumer
adds policy to the shared store.

## Pure contract

`Digest(algorithm, value)` is immutable. `algorithm` matches
`[a-z][a-z0-9_-]{0,31}`; `value` is exact immutable bytes, 1–64 bytes long.
`hex` is the canonical lowercase encoding. A hexadecimal constructor rejects
uppercase, invalid/odd encoding and invalid lengths instead of repairing them.
The address carries no filesystem path or authority to execute its contents.

`HashAlgorithm(name, digest_size, hash_bytes)` is an explicitly injected,
immutable algorithm description. `digest_size` is an integer from 1 through
64, not a boolean. The callable must return exact immutable bytes of that
size and is required to be deterministic and pure. No algorithm or host
provider is selected implicitly. Hash collision resistance is an assumption
of the selected algorithm, not something the store proves.

The narrow `ObjectBackend` protocol has only:

```text
read(address: Digest) -> bytes
put_if_absent(address: Digest, data: bytes) -> bytes
```

`read` uses `KeyError` for absence. `put_if_absent` returns the actual stored
bytes, whether newly inserted or already present; it never overwrites an
addressed object. The facade needs no list, delete, clock, environment, network,
process or native-file API. Consumers explicitly choose and bind their backend.

`VerifiedCAS(backend, algorithm)` provides:

```text
put(data: bytes) -> Digest
get(address: Digest) -> bytes
```

On put, derive the address, call no-replace insertion, then verify the returned
bytes both equal the requested payload and hash to the address. Existing corrupt
objects are errors, not cache hits to ignore or overwrite. On get, verify the
returned bytes every time. Wrong algorithm or digest length fails before any
backend call. No digest-only success is a substitute for available object bytes.

Errors distinguish invalid digest/algorithm/provider output, missing object,
corrupt object, backend failure (retaining its cause) and object-size refusal.
The facade preserves its own typed errors and wraps other backend failures;
only an actual missing-key result becomes missing-object. Provider/backend
protocol violations are explicit failures. Exported names are `InvalidDigest`,
`MissingObject`, `CorruptObject`, `BackendError` and `ObjectTooLarge`.

`MemoryBackend` is a public, per-instance, in-memory implementation. Pure core
and memory imports must not import or initialize native filesystem or legacy
adapters. There is no default filesystem backend, environment-derived root or
global service locator.

## Explicit filesystem adapter

`LinuxFileBackend(root, *, max_object_bytes)` is an application-selected binding
(`FileBackend` remains as a backwards-compatible alias),
not authority granted by a hash or a package import. The root must already
exist as a real directory. The adapter creates no implicit ancestors and reads
no root from the environment. `max_object_bytes` is an explicit positive
integer bound. The initial qualified profile is Linux/POSIX; unsupported hosts
refuse explicitly rather than use a weaker fallback.

The adapter owns its held descriptor and exposes `close` plus context-manager
entry/exit. Close is idempotent; operations after close refuse. Consumers bind
one adapter for a scope, rather than leak a new descriptor for every object.

Objects use `<root>/<algorithm>/<hex>`, matching the pilot's current SHA-256
layout. The adapter pins the root, uses root-relative descriptor operations and
no-follow namespace/object opens, refuses special/unbounded/unstable objects,
and confines publication to that held root. It writes a private exclusive
`.pending-*` temporary, publishes without replacing an existing address, and
deletes only its own temporary. Existing bytes are returned for facade
verification. Symlink entries, namespace replacement, corrupt existing objects
and partial writes must not become successful insertions or out-of-root access.
Document the precise held-root and concurrent-writer assumptions; this is not
a general hostile-host sandbox or a proof that filesystem APIs cannot fail.
The first profile requires descriptor-relative opens, no-follow/nonblocking
flags and hard-link no-replace publication. Temporary names may use a local
counter with a bounded 64-attempt exclusive-create retry; they need no ambient
clock, randomness or process identifier. Predictable names never authorize
replacing/following an existing entry. Only a successfully owned temporary is
eligible for removal.

The package's capability manifest must use the existing schema's fs operation
objects. Relative object-name patterns describe the selected backend's needed
operations; they do not grant all-host filesystem authority. The consumer binds
the actual root. Record the current generation gap: this profile's small manual
backend protocol and selected host adapter are not generated runtime enforcement.
Pure core/memory use does not acquire the native adapter's authority merely
because the package also exposes that optional adapter.

Crash recovery, directory-fsync durability, WALs, packing, compaction, prefix
lookup, enumeration, deletion/GC, streaming large objects, remote backends and
concurrent graph transactions are not introduced by this profile.

## Legacy Python import compatibility

Preserve all existing public exports and `_decode_hex_prefix`/`Key` attributes.
A literal lazy compatibility module may retain the previous implementation;
new core/memory imports must not eagerly load it. Preserve exported object
identity and original `__module__` names so existing pickle/type references do
not silently move. Existing legacy behavior remains covered by its unchanged
tests. New APIs do not silently redefine the legacy SHA-1 address format.

## Acceptance

Test independent memory and filesystem round trips, deduplication and identical
addresses; algorithm injection; Git-shaped opaque objects without Kiln imports;
corrupt existing-object insertion/read refusal; missing versus I/O error
distinction; wrong algorithm/length before backend access; invalid/slashed
algorithm names; malformed provider output; exclusive publication and owned
temporary cleanup; root/namespace/leaf symlink and replacement refusal; bounded
special-file reads; and import isolation from native/legacy adapters.

Run the entire existing CAS package tests, lint and coverage, retaining legacy
compatibility cases. The pure core should exceed 95% statement coverage. Update
the package README, changelog, capability declaration and build metadata as
needed. Kiln's adapter must consume the public brick rather than retain a second
storage implementation, and bind the relevant brick implementation bytes into
its action identities and CAS records.
