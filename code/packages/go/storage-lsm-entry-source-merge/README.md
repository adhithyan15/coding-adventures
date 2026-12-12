# LSM Entry Source Merge

This package performs a bounded k-way merge over pull-based streams of
versioned memtable entries. It keeps one detached head per source, validates
strict internal-key order, and resolves exact-key duplicates in favor of the
earliest source. Distinct sequence versions and tombstones remain in the
output. Sources are caller-owned and are never closed by the cursor.

```go
cursor, err := storagelsmentrysourcemerge.NewCursor(sources,
    storagelsmentrysourcemerge.Limits{
        MaxFanIn:             8,
        MaxRetainedHeadBytes: 1 << 20,
    },
)
if err != nil {
    return err
}
for {
    entry, ok, err := cursor.Next()
    if err != nil {
        return err
    }
    if !ok {
        break
    }
    consume(entry)
}
```

The retained-head budget counts each live current key and value owned by the
cursor. Peak cursor-owned payload is bounded by that budget plus one detached
output entry while a tie cohort advances. The budget counts live key/value
payload lengths; source buffers and allocator slack are outside that accounting.
Source, malformed-key, ordering,
and byte-limit errors are terminal; later calls return the same error without
another source read. A failed tie advance does not emit that key, so all
previously returned entries remain a valid prefix.

The package does not open or close sources, create temporary runs, or write
tables. A caller that merges in passes owns those resources and must preserve
source ordinals between passes so earliest-run tie precedence stays stable.
