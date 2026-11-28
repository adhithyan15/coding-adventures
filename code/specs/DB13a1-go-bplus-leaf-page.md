# DB13a1 — Encode one B+ tree leaf page

Store ordered records and their next-leaf link in one fixed-width
page. A parent page will choose the first leaf for a scan. The
scanner can follow the persisted next links after reading it.
[Slotted pages](DB11c1-go-slotted-page-codec.md) · [Key and value records](DB10c-go-key-value-record.md) · [B+ tree audit](DB-A02d1-go-bplus-tree-validator.md)

Add the pure Go package `storage-bplus-leaf-page`.

```go
const NoNextPage int64 = -1

type Entry struct {
    Key   []byte
    Value []byte
}

type Leaf struct {
    NextPage int64
    Entries  []Entry
}

func Encode(width int64, leaf Leaf) ([]byte, error)
func Decode(page []byte) (Leaf, error)
```

Use the existing canonical `DBSP` slotted page. Slot zero is live
and contains a 16-byte header. Header offsets 0 through 3 hold
ASCII `DBBL`. Offset 4 contains version 1. Offsets 5 through 7
are zero. Offsets 8 through 15 contain an unsigned little-endian
link. Zero represents `NoNextPage`. Every other admitted value is
the next page ID plus one. The largest wire value is
9,007,199,254,740,991. The range admits every portable page ID
and keeps the leaf independent of a specific page reservation.

Each remaining slot is live and contains one canonical DB10c
record. Entries are strictly increasing in unsigned lexicographic
byte order. An empty key is valid and sorts before any nonempty
key. Empty values and a leaf with no entries are valid. Slotted
page packing determines the exact offsets and padding.

Both operations first require a width of 36 through 65,536
inclusive, using `ErrLeafWidth`. Encode checks the signed next
link with `ErrNextPage`, then reserves space for the outer header,
live header slot and each entry's eight-byte directory slot and
four-byte record prefix. A directory and prefix set that cannot
fit returns the slotted codec's `ErrPageFull`. This bounds the
number of entries before allocating any temporary slice. Visit
entries in ordinal order. Check strict key order with `ErrKeyOrder`
before checking that entry's key and value bytes against the
remaining payload space. Exhausting that space also uses
`ErrPageFull`. Validate the full budget before encoding the slots
with the existing codecs. Return detached bytes on success and nil
on refusal.

Decode preserves the slotted codec's first error after the width
check. Require slot zero to be live with the exact header length,
magic, version and zero reserved bytes, using `ErrLeafHeader`.
Check the unsigned link before narrowing, using `ErrNextPage`.
Visit each following slot in physical order. Use `ErrLeafSlot`
for a tombstone, preserve the key/value decoder's error for invalid
record bytes, then check strict key order with `ErrKeyOrder`.
Return zero `Leaf` on refusal. Successful decoded keys and values
are detached. Empty entries are nil. A tree-level checker will
check reservation membership, self-links, chain cycles and exact
successor identity against the tree's owned leaves.

Compare complete page images with an independent byte model,
including empty pages, exact fills, variable-length prefix keys,
duplicate keys, upper links, malformed slots and mixed-fault order.
Run both build lists, coverage, race, vet, guided inputs and clean
mutation controls for admitting duplicate keys and shifting the
persisted link boundary.

## Local verification

The implementation is in `42e91357dc3`. A separate byte model
matched 16,900 leaf shapes, including 2,292 admitted small pages
with exact bytes. It also checked a 4,096-entry leaf, exact fits
at the maximum width, malformed links and detached records.
Race, vet and emulated Linux/386 passed.

Both command lists passed at 96.6% statement coverage with race,
vet and tidy. The uncovered encoding refusals are lower codec
checks reached only if the verified capacity assumptions change.
The package passed 100,000 guided inputs and both clean mutation
controls. Build discovery gained only the leaf package and its
four expected edges.
