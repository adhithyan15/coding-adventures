# DB20a — Order and encode versioned keys for a LevelDB-style memtable

Add a small Go library for ordered internal keys. Encode a user key as raw
bytes followed by an eight-byte little-endian tag. The tag stores a 56-bit
sequence above an eight-bit kind. Use kind 0 for deletion and kind 1 for a
value. Accept an empty user key and sequence zero. Restrict this reference
profile to encoded keys that fit in 65,536 bytes, including the eight-byte
tag. Larger keys require a separate storage-format decision.

Compare valid encodings by unsigned user-key bytes in ascending order. For
the same key, compare the whole numeric tag in descending order. A more
recent record precedes an older record, and a value precedes a deletion at
the same sequence. Reject invalid width or kind before comparing. Encode
rejects sequence overflow and unknown kinds. Encode and Decode own their
returned bytes. The comparator borrows input bytes only for the duration
of the call. Use typed errors and zero results on refusal.

Verify independent wire bytes for zero and maximum sequences, prefixes,
empty and non-ASCII keys, and both kinds. Enumerate bounded ordered triples
and compare against a separate tuple oracle. Check symmetry, transitivity,
malformed input, detached bytes, exact width boundaries, guided fuzz and
named ordering mutants. Run both recipes, dependency checks, race, vet,
tidy, Linux/386 execution and Windows compilation. This package defines the
reference memtable key contract. The persistent engine and interoperability
checks follow in separate items.
