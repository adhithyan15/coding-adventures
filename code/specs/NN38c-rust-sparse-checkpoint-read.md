# NN38c — Portable sparse checkpoint reads

The sparse checkpoint reader captures a fixed authoritative root from a
caller-provided source and follows immutable index records to selected pages.
It supports the sparse replay's 16-way, five-level index with 1,048,576
logical pages. Its wire namespace is separate from the NN38a and NN38b
paged stores.

## Source and snapshot

The application provides a `RecordSource` with authority to read the current
root and immutable records addressed by digest. Opening `SparseCheckpoint`
reads the current root exactly once, verifies its layout and integrity, and
checks the expected training-profile identity. Later reads follow that
captured root after a newer generation becomes current.

The application coordinates authoritative root acquisition with retention of
all objects reachable from that root. A shared lease held for the reader's
lifetime or an application-managed root pin can supply this contract. Source
implementations settle root publication before exposing the current record.
A missing named record returns an error. The reader chooses its root from
the source's authoritative record and never enumerates candidate objects.

The reader supplies a fixed-capacity byte slice for each request. A source
reports absence or the full stored extent, including when the record exceeds
the supplied capacity. It can inspect extent and report an oversized record
without reading a body. A report of the expected extent requires filling the
whole slice. The reader checks extent before decoding. Source I/O, missing
physical records, wrong extents, bad digests, and invalid semantic fields
have typed errors.

## Wire records

Integers and floating-point words are little-endian. SHA-256 checks record
integrity. Root authority and the retention lease belong to the application.

- The 152-byte root is magic `NVROOT01`, version `u16` (1), depth `u16` (5),
  logical page count `u32` (1,048,576), cursor `u64`, profile identity
  (32 bytes), highest-level node digest (32 bytes), last request fingerprint
  (32 bytes), and SHA-256 of the preceding 120 bytes. Cursor zero uses zero
  node digest and zero fingerprint. A positive cursor requires a nonzero
  node digest.
- A 528-byte node is magic `NVNODE01`, level `u8` (1 through 5), seven zero
  bytes, and sixteen child digests. Check its expected level and SHA-256
  digest. Select the corresponding index nibble, highest first. A zero
  child denotes a logically absent subtree. At level one a nonzero child
  identifies the selected page.
- A 52-byte page is magic `NVPG0001`, page index `u32`, revision `u64`,
  and four finite binary64 values, in two-weight then two-optimizer order.
  Verify the digest of the complete record. The page index must match
  the request and revision must fall within 1 through the captured cursor.
  Unchanged pages can retain older revisions. Finite bits include signed
  zeros and subnormals.

## Bounds

Valid indices range from 0 through 1,048,575. Reject an out-of-range index
before requesting any path record. Opening needs one 152-byte root.
A lookup needs at most five 528-byte index records and one 52-byte page.
A first open and selected read therefore request at most 2,844 content
bytes. A zero child terminates lookup early. The bounds describe the
library's requests to its source and exclude host metadata, leases and
filesystem transfer.

The reader validates the selected path and returns the complete selected
pair. The application supplies writing, publication, leases, retention,
reclamation, and any offline full-index audit.
