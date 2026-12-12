# DB13a2 — Encode one B+ tree internal page

An internal page holds separators and child identities. A later
lookup chooses the right child of the greatest separator at or
below its key. A key below the first separator follows the
leftmost child.
[B+ leaves](DB13a1-go-bplus-leaf-page.md) · [Route invariants](DB-A02d1-go-bplus-tree-validator.md)

Add the pure Go package `storage-bplus-internal-page`.

```go
type Separator struct {
    Key       []byte
    RightPage int64
}

type Internal struct {
    LeftPage   int64
    Separators []Separator
}

func Encode(width int64, node Internal) ([]byte, error)
func Decode(page []byte) (Internal, error)
```

Use the canonical `DBSP` slotted page. Slot zero is live and has
a 16-byte header. Header offsets 0 through 3 hold ASCII `DBBI`.
Offset 4 holds version 1. Offsets 5 through 7 are zero. Offsets 8
through 15 carry the leftmost child link as an unsigned
little-endian integer. A child link is its zero-based page ID
plus one. The admitted wire range is 1 through
9,007,199,254,740,991, inclusive.

Each later slot is live and stores a DB10c record. The record's
key is the separator. Its value is exactly the eight-byte wire
link for that separator's right child. Separators are strictly
increasing by unsigned lexicographic key bytes. Empty separator
keys are valid. An empty list represents a single left child.
The later tree checker owns reachable node occupancy, distinct
child identity, reservation membership and descendant bounds.

Both operations check 36 through 65,536 bytes inclusive, using
`ErrInternalWidth` on refusal. Encode validates the left child
with `ErrChildPage`. It then reserves space for the fixed
headers and 20 fixed bytes per separator, covering its directory
slot, length prefix and right-child bytes. Use the slotted
codec's `ErrPageFull` when the fixed space cannot fit. Visit the
separators in ordinal order. For each, check key order with
`ErrKeyOrder`, validate the right child with `ErrChildPage`, then
check the key size against the remaining budget with
`ErrPageFull`. Finish all budget checks before allocating
temporary record slices. Encode with the admitted codecs and
preserve any lower refusal. Success returns detached bytes.

Decode preserves slotted codec errors after its width check.
Use `ErrInternalHeader` for a missing, removed or malformed
header, then validate the left child with `ErrChildPage`.
For each remaining slot, use `ErrInternalSlot` for a tombstone,
then preserve the key/value decoder error. Check key order
before validating the right link. Use `ErrChildPage` for a
wrong-width link or a wire value outside the admitted range.
Return owned key bytes and nil for an empty separator list.
Refused decodes return zero `Internal`. Refused encodes return
nil bytes.

Verify full physical page bytes, both child boundary links,
exact fills, proper-prefix keys, all typed orders, malformed
child widths and detached buffers. Run both build lists,
coverage, race, vet, guided inputs and clean mutation controls
for admitting a zero wire child and reading the wrong right
child slot.

## Local verification

The implementation is in `f8919ce9725`. An independent byte
model matched 30,723 internal page decisions, including 5,106
admitted small pages with exact bytes. It checked proportional
capacity, maximum width, exact child link widths, and precedence
when a key and a child link are both invalid. Race, vet and
emulated Linux/386 passed.

Both command lists passed at 97.1% statement coverage with race,
vet and tidy. The package passed 100,000 guided inputs and both
clean mutation controls. The build graph gained only the internal
page package and its four expected edges.
