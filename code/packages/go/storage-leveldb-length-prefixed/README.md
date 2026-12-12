# Storage LevelDB Length-Prefixed

This package reads and writes bounded length-prefixed byte fields from LevelDB
1.23 manifests. It composes the checked `storage-leveldb-varint` codec with a
caller-supplied maximum size.

`Read` returns a borrowed payload slice, the prefix-plus-payload byte count,
and an error. It leaves trailing input untouched. The borrowed slice has
exact capacity so appending cannot reach later fields. The caller must keep
input stable while using the field and copy it before retaining it beyond that
period. The package never writes to or retains the input.

The declared length is checked against `maxBytes` before payload availability.
Thus a permitted but incomplete value returns `ErrShortPayload`, while an
oversized declaration returns `ErrFieldTooLarge` even if no payload bytes
follow. Truncated and over-width varints preserve the exact lower error.

`Encode` checks the input length against `maxBytes` before allocating, then
returns a detached canonical uint32-varint prefix followed by the payload.
Lengths whose complete encoded extent cannot fit in an `int` return
`ErrFieldTooLarge` without modifying the input.

```go
field, consumed, err := storageleveldblengthprefixed.Read(input, 1<<20)
```

```go
encoded, err := storageleveldblengthprefixed.Encode(field, 1<<20)
```

This layer only extracts bytes. VersionEdit tags, key validation and field
encoding remain with their own callers.
