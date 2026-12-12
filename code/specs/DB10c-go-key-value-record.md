# DB10c — Encode one opaque key and value pair

Give ordered storage packages a shared record representation. Store
the key boundary explicitly so one record can carry arbitrary key
and value bytes. The first page-backed B+ leaf will use it.
[Page addressing](DB11a-go-page-addressing.md)

Add the pure Go package `storage-key-value-record`.

```go
const KeyLengthBytes = 4

func Encode(key, value []byte) ([]byte, error)
func Decode(record []byte) (key, value []byte, err error)
```

The record begins with a little-endian unsigned 32-bit key length,
followed by the key bytes and then the value bytes. Empty keys and
values are valid. Preserve all bytes, including zeros. The encoded
record fits between four bytes and the existing maximum page
width, inclusive.

Encode validates the aggregate width before allocating. Use
`ErrRecordWidth` when the header, key and value exceed the bound.
Use subtraction or another checked calculation for the remaining
capacity. Return independently owned record bytes after success.
An encoding refusal returns nil bytes.

Decode checks the total width first with `ErrRecordWidth`. Then
require the key length to fit in the bytes after its header and
return `ErrKeyLength` for that refusal. Check the unsigned width
before narrowing it for an index. The bytes after the key belong
to the value. Return detached key and value bytes, with nil for
an empty component. A refused decode returns nil for both.

Compare exact byte vectors and an independent width model. Include
empty components, overlapping input slices, the exact maximum and
one extra byte, large unsigned headers, truncations and ownership
after changing returned bytes. Run both build lists, coverage,
race, vet, guided inputs and controls for shifting the key boundary
or accepting a key length past the record end.

## Local verification

The implementation is in `38b5e8aed9c`. An independent byte model
matched 65,761 encode and decode cases, including overlapping data,
both empty components and exact width boundaries. It matched 357
separate raw length decisions, including headers too large for a
signed 32-bit index. The independent caller passed race, vet and
emulated Linux/386.

Both command lists passed at 100% statement coverage with race,
vet and tidy. The package passed 100,000 guided inputs and both
named mutation controls. Build discovery gained only this codec
and its two expected dependencies.
