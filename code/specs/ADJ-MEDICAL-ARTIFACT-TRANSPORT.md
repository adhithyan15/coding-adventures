# Medical artifact transport: streams, not disks

The byte-reader training controller accepts an explicit checkpoint journal;
the router/expert loader must likewise accept transport independent of disk.
This slice supplies portable bounded byte transfer for immutable model or
checkpoint parts. It does not implement a cloud SDK or choose a native backend.

## Consumer interfaces

- `Reader.open(part)` scopes an iterator of nonempty bytes chunks for exactly one granted
  immutable part, identified by logical name, SHA256 and declared byte length.
- `Publisher.stage(artifact, expected_version)` opens an unpublished transaction
  on an already scoped logical destination. Reader and staging contexts release
  their resources even on integrity or transfer failure. The returned context supports
  `write(part_name, chunk)` and `commit() -> Snapshot`.
- A snapshot combines the exact immutable artifact descriptor with an opaque
  publication version. Publication must compare-and-swap the expected version;
  `None` means never published, not missing/corrupt state of an existing store.

Names and versions are logical identifiers, not paths, URLs, descriptors or SDK
objects. A local directory, object store, virtual filesystem or memory backend
can implement these same interfaces. Consumer bindings limit which objects and
destinations are granted; this interface is not a sandbox or an authority mint.

## Integrity, budgets and transactions

An artifact has1..16 distinct parts; each contains1..64MiB and the artifact is
at most256MiB. Names are at most128 ASCII letters/digits/dot/underscore/hyphen,
excluding dot/dotdot and path separators. SHA256 strings are exactly64lowerhex.
Each chunk is1..64KiB, at most65,536 chunks per part. Validate counts/types before
sets, allocation or provider calls. Reject premature/extra/empty/oversized chunks
or wrong hashes. Complete receipt/descriptor identities are immutable.

`fetch(part, reader)` buffers one bounded part and returns bytes only after its
complete hash and length match; numerical/model parsing must happen afterward.
`transfer(artifact, reader, publisher, expected_version=...)` streams to private
staging and calls commit only after every part validates. No partial publish,
automatic retry, fallback model or last-writer-wins overwrite. Exceptions close
the staging context without committing; failed/incomplete evidence preservation
belongs to the explicit backend. A backend may use object-store multipart upload
and immutable objects followed by conditional head publication, or fsync/rename
on POSIX. It must provide equivalent snapshot/conditional-publication semantics.

Streaming transport does not imply incremental NumPy decoding: a compressed
weight part may still require bounded full materialization after verification.
SHA256 detects changed bytes relative to a trusted descriptor, not authenticity.
Provider truth, cloud credentials, network policy, crash durability, atomicity and
scope enforcement require separate adapter qualification. No I/O or discovery is
performed by importing this library, and no ambient native default exists.

## Qualification

Exercise uneven chunk boundaries and both single-part paging and multipart
publication using explicit memory/remote-like providers. Reject changed content,
invalid budgets/descriptors, stale versions, interrupted transfers, false commit
receipts and missing providers. Verify the backend never receives a commit on
partial/integrity failure, and scoped bindings never request sibling parts.
Existing model/source/optimizer/clinical/scientific gates remain unchanged.
