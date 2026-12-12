# DB20b — Compose the ordered skip list and internal-key codec for snapshot reads

Add an independently importable in-memory versioned memtable. Use the
existing standalone `skip-list` package with a comparator over the
canonical `storage-lsm-internal-key` order. Insert values and deletion
markers by user key and sequence. A comparator-equal internal key
replaces the value of that exact entry. Input bytes become the
memtable's own bytes and returned value bytes are detached.

To read at a snapshot sequence, form the same user's internal key with
the snapshot sequence and highest supported kind. Seek the first
greater-or-equal entry. Return missing if there is none or it belongs
to the next user key. Otherwise return the exact sequence plus a value
or a deletion outcome. An admitted deletion shadows every older value
for that user. A present empty value is distinct from both missing and
deleted. Reject invalid sequence or key width before editing or seeking.
This in-memory component has a single mutable owner. Snapshot sequence
assignment, immutable handoff, iteration, and concurrent publication
have separate contracts.

Check every snapshot across bounded insertion, replacement and deletion
histories against an independently written version-map oracle. Include
empty and prefix keys, arbitrary bytes, zero and maximum sequence,
same-sequence kind ordering, detached inputs and outputs, and missing
next-user cases. Run native tests, race and vet, guided fuzz, named
negative controls, dependency closure, Linux/386 execution and Windows
compilation. Keep package boundaries and conformance cases portable.
