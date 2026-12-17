# Content-addressable storage

CAS02 is a reusable opaque-byte store. It has no build graph, workflow,
language, JSON or Git-object policy. The existing SHA-1 API remains available
as a separate compatibility profile; other language ports keep that original
contract until they explicitly adopt CAS02.

## Explicit backend and algorithm

```python
import hashlib
from coding_adventures_content_addressable_storage import (
    HashAlgorithm, MemoryBackend, VerifiedCAS,
)

sha256 = HashAlgorithm("sha256", 32, lambda data: hashlib.sha256(data).digest())
cas = VerifiedCAS(MemoryBackend(), sha256)
address = cas.put(b"opaque bytes")
assert address.hex == hashlib.sha256(b"opaque bytes").hexdigest()
assert cas.get(address) == b"opaque bytes"
```

Hash providers are explicit, deterministic pure functions. `Digest` is an
immutable algorithm-qualified address with strict lowercase `.hex` and
`Digest.from_hex(algorithm, text)` conversion. It carries no native path or
execution authority. There is no default hash or backend.

The only backend operations are `read(address)` and
`put_if_absent(address, data)`. The latter returns actual stored bytes without
replacing an existing object. `VerifiedCAS` checks every returned object;
put also checks exact requested-byte equality, including with a deliberately
weak/colliding provider. A corrupt existing object is an error, not a cache hit
or a repair opportunity.

A Git-like consumer can supply SHA-1 or SHA-256 and serialize its own
`b"blob 5\0hello"`; the CAS stores those opaque bytes unchanged. Compression,
refs, commits, packs and consumer-specific object types belong elsewhere.

## File-like and browser-style providers

The same unchanged facade accepts a consumer-defined file container. For
example, a virtual container may hold `io.BytesIO` streams and implement
`lookup(address)` plus an atomic `insert_once(address, data)` operation:

```python
class FileLikeBackend:
    def __init__(self, files):
        self.files = files  # explicitly supplied virtual-file capability

    def read(self, address):
        return self.files.lookup(address).getvalue()

    def put_if_absent(self, address, data):
        return self.files.insert_once(address, data).getvalue()

cas = VerifiedCAS(FileLikeBackend(my_virtual_files), sha256)
```

This provider needs no native paths, OS file descriptors or implicit filesystem
selection. The container must supply atomic insert-if-absent and return the
actual stored bytes; `VerifiedCAS` still checks round trips and corruption.
The CAS02 API is synchronous. A browser binding must satisfy that contract;
asynchronous storage/OPFS adapters and real browser runtime qualification need
their own profile. A guarded isolated-interpreter test exercises this virtual
file provider with known native-resource operations and adapter imports denied,
including direct built-in/OS I/O during put/get. This is a regression guard,
not exhaustive independent effect analysis or a proof against every possible
bypass. It establishes host-free provider substitution, not production browser
support; generated capability enforcement and independent analysis remain gaps.

## Explicit filesystem binding

```python
from pathlib import Path
from coding_adventures_content_addressable_storage import LinuxFileBackend

root = Path("/absolute/path/to/my-private-objects")
root.mkdir(mode=0o700)  # caller creates and grants this directory explicitly
with LinuxFileBackend(root, max_object_bytes=128 << 20) as backend:
    cas = VerifiedCAS(backend, sha256)
    address = cas.put(b"same generic object API")
    assert cas.get(address) == b"same generic object API"
```

The initial qualified file backend is Linux/POSIX. Unsupported hosts refuse;
core and memory work independently. File objects live at
`<root>/<algorithm>/<hex>`. The adapter holds the explicitly selected root
descriptor and uses descriptor-relative, no-follow namespace/object operations,
exclusive bounded-counter pending names and hard-link no-replace publication.
Only an identified owned pending file may be removed. Existing corrupt bytes,
symlinks, special files, unstable reads and observed namespace/name replacement
fail instead of becoming success. `close()` is idempotent; operations after
close refuse. Always use a context manager or close a bound backend explicitly.

The root is a private caller-controlled store. Cooperative writers may insert
but must not rename namespaces or replace another writer's pending entries.
Checks detect observed replacement; this is not an adversarial-host sandbox or
an atomic transaction against arbitrary hostile directory renames. Ancestor
selection is trusted. Object opens use `O_NONBLOCK` before regular-type checks;
this avoids FIFO blocking but does not promise metadata-first device admission.
Directory-fsync crash durability, WAL/recovery, packing, GC, listing, remote
backends and streaming are outside this first profile.

`InvalidDigest`, `MissingObject`, `CorruptObject`, `BackendError` and
`ObjectTooLarge` distinguish invalid selection/provider output, absence,
corruption, I/O failure and explicit size refusal. Backend failures retain their
cause. Errors identify addresses/failure kinds, never raw payload bytes.

## macOS filesystem profile

`MacFileBackend` (imported from `...content_addressable_storage.macos`,
not the package root) is the Mac-specific backend: same
`<root>/<algorithm>/<hex>` layout and narrow protocol, implemented over
portable POSIX operations with honestly documented guarantee deltas (see
its docstring). Linux consumers keep `LinuxFileBackend`.

## Import and capability boundaries

`core.py` and `memory.py` import no filesystem or legacy adapter. The package
root lazily exposes `LinuxFileBackend` (plus the `FileBackend` alias) and legacy names; a pure import selects no
host provider. The capability manifest's paths describe operations relative to
an explicitly bound root, not global authority. The backend protocol is a narrow
manual bridge: generated interfaces and runtime binding enforcement remain a
documented gap. Legacy `LocalDiskStore` retains its historical clock and
self-process metadata behavior; CAS02 uses neither. Existing legacy type names
and pickle references remain rooted at the original package import path.

## Verification

Run `bash BUILD` (or BUILD_windows on Windows). The unchanged legacy TAP suite
and new standard-library unittest suite are both required. New tests cover
independent memory/filesystem use, generic Git-shaped payloads, strict hashes,
corruption, imports, legacy identity, no-replace races, replacement refusals,
partial writes, bounds and descriptor lifetime. Filesystem qualification is
explicitly Linux-only; no skipped host case is native runtime evidence.

---

# Legacy SHA-1 compatibility profile

Generic content-addressable storage (CAS) with a pluggable backend and SHA-1
integrity verification.

Content-addressable storage maps *the hash of content* to the content itself.
The hash is both the address and an integrity check: if the stored bytes don't
hash to the address you requested, the store is corrupt — no separate checksum
needed.

## Quick Start

```python
from coding_adventures_content_addressable_storage import ContentAddressableStore, LocalDiskStore
import pathlib, tempfile

with tempfile.TemporaryDirectory() as tmp:
    store = LocalDiskStore(pathlib.Path(tmp))
    cas = ContentAddressableStore(store)

    # Store bytes — SHA-1 is computed automatically
    key = cas.put(b"hello, world")
    print(key.hex())  # e.g. "8ddd8be4b179a529afa5f2ffae4b9858..."

    # Retrieve by key — hash is verified on the way back out
    data = cas.get(key)
    assert data == b"hello, world"

    # Abbreviated prefix lookup (like `git show a3f4b2`)
    full_key = cas.find_by_prefix(key.hex()[:8])
    assert full_key == key
```

## How It Fits in the Stack

```
git-object   ← adds type headers ("blob N\0content"), tree/commit/tag parsing
    │
   cas        ← this package: hash → store/retrieve raw bytes
    │
BlobStore     ← LocalDiskStore (here) or S3Store / custom (elsewhere)
```

The CAS layer is intentionally unaware of Git object types, compression, or
pack files. Those concerns belong in layers above and below.

## Storage Layout (LocalDiskStore)

Objects are stored at `<root>/<xx>/<38-hex-chars>`, matching Git's
`.git/objects/` layout:

```
objects/
  a3/
    f4b2c1d0e9f8a7b6c5d4e3f2a1b0c9d8e7f6a5   ← 38-char remainder
  fe/
    9a3b…
```

Splitting on the first byte (up to 256 subdirectories) prevents any single
directory from growing too large — the same reason Git chose this layout.

Writes are atomic: content is written to a temp file named
`<hash>.<pid>.<time_ns>.tmp`, then `os.replace()` moves it into place.

## Custom Backend

Implement `BlobStore` to use any storage backend:

```python
from coding_adventures_content_addressable_storage import BlobStore, ContentAddressableStore

class MyS3Store(BlobStore):
    def put(self, key: bytes, data: bytes) -> None: ...
    def get(self, key: bytes) -> bytes: ...
    def exists(self, key: bytes) -> bool: ...
    def keys_with_prefix(self, prefix: bytes) -> list[bytes]: ...

cas = ContentAddressableStore(MyS3Store())
```

## Error Hierarchy

```
CasError
├── CasStoreError         — backend raised an exception
├── CasNotFoundError      — key does not exist in the store
├── CasCorruptedError     — stored bytes don't hash to the requested key
├── CasAmbiguousPrefixError — prefix matches multiple objects
├── CasPrefixNotFoundError  — prefix matches zero objects
└── CasInvalidPrefixError   — empty string or non-hex characters
```

## API

### `key_to_hex(key: bytes) -> str`
Convert a 20-byte SHA-1 key to a 40-character lowercase hex string.

### `hex_to_key(hex_str: str) -> bytes`
Parse a 40-character hex string into a 20-byte key. Raises `ValueError` on
invalid input.

### `BlobStore` (abstract base class)
Subclass to implement a storage backend. Methods: `put`, `get`, `exists`,
`keys_with_prefix`.

### `ContentAddressableStore(store: BlobStore)`
Wraps a `BlobStore` with hashing, integrity verification, and prefix lookup.

- `put(data: bytes) -> bytes` — hash, store, return 20-byte key
- `get(key: bytes) -> bytes` — fetch and verify integrity
- `exists(key: bytes) -> bool` — check presence without fetching
- `find_by_prefix(hex_prefix: str) -> bytes` — resolve abbreviated hash

### `LocalDiskStore(root: pathlib.Path)`
Filesystem backend using Git-style 2/38 fanout layout.

## Python Port Notes

This is a port of the Rust `coding-adventures-content-addressable-storage` package. Key differences:

- Python's `hashlib.sha1()` is used directly (no dependency on
  `coding-adventures-sha1`), because Python's stdlib provides SHA-1 while
  Rust's does not.
- The Rust `BlobStore` trait's associated `Error` type collapses to plain
  exceptions in Python.
- The Rust `[u8; 20]` fixed-size array becomes `bytes` (always 20 bytes).
- Match statement (Python 3.10+) mirrors Rust's `match matches.len()`.
