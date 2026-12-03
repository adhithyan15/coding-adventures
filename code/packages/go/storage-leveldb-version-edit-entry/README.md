# Storage LevelDB VersionEdit Entry

This package decodes one typed field group from a LevelDB 1.23 `VersionEdit`.
It composes the shared compatible varint codec and bounded length-prefixed
field reader. It does not decode whole records or validate internal-key tags.

`Read` returns one `Entry`, the consumed wire length, and an error. Unknown
tags, including retired tag 8, are rejected. Levels are restricted to the
seven on-disk levels. Comparator bytes may be empty, while internal key fields
must be nonempty and are otherwise kept opaque. All byte fields are exact-cap
borrowed slices into the supplied input. Keep that input stable while using
them and clone fields at an ownership boundary.

```go
entry, consumed, err := storageleveldbversioneditentry.Read(input, 1<<20)
```

The caller applies the decoded entry to a VersionEdit state machine and checks
internal-key structure and ordering in its corresponding layer.
