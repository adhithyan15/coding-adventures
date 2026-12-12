# Storage LevelDB VersionEdit

This package decodes one bounded LevelDB 1.23 `VersionEdit` record using the
typed entry reader. It records optional scalar presence, preserves compact
pointer and new-file order, and stores unique deleted-file pairs in sorted
order. `Encode` emits the corresponding canonical singletons and repeated
fields using the pinned serializer's wire order. It does not apply a version
change or validate internal-key structure.

```go
edit, err := storageleveldbversionedit.Decode(record, 10_000, 1<<20)
canonical, err := storageleveldbversionedit.Encode(edit, 16<<20, 1<<20)
```

The entry cap counts every declaration, including duplicate singleton and
deletion tags. A repeated scalar or comparator replaces its prior value. Any
malformed later entry rejects the entire record and returns a zero `Edit`.
Comparator and internal-key bytes are detached from the caller's record.
Encoding preflights every emitted entry before allocating the output. It sorts
and deduplicates a private copy of deletion pairs, leaving the `Edit` unchanged.

Optional values distinguish absent from explicitly encoded zero or empty.
Compact pointers and new files remain in wire order. Deleted file pairs are
deduplicated and sorted by level then file number, matching LevelDB's set.
