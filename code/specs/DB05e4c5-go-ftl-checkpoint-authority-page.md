# DB05e4c5 — Guard one checkpoint authority page on NAND

The authority record marks publication at a single physical page. A
zero terminal marker becomes durable only after every byte of its
52-byte FTCA payload. A cut after programming and before acknowledgement
therefore leaves a complete candidate for mount to validate.
[Authority frame](DB05e4c4-go-ftl-checkpoint-bank-authority.md) · [NAND program cuts](DB04b1-nand-page-program-cuts-go.md)

Add Go `ftl-checkpoint-authority-page` with `SlotSize = 53`.

```go
func EncodeSlot(record authority.Record) ([SlotSize]byte, error)
func Program(before nand.PageState, record authority.Record, cut nand.Cut) (nand.Outcome, error)
func Inspect(page nand.PageState) (authority.Record, envelope.SlotState, error)
```

EncodeSlot uses FTCA Encode, followed by a zero marker. It returns
the zero array on a refusal. Program encodes before applying the
real NAND cut transition at width 53. Preserve both the codec's and
NAND's exact errors and the transition's outcome.

Reuse the existing 53-byte envelope checker in
`ftl-mapping-record-page`. An unprogrammed, erased page is Erased.
A programmed page with an erased terminal marker is Spent, including
a zero-byte cut after acceptance. A programmed page with a zero
terminal marker is eligible for FTCA Decode. Preserve the lower
invalid-page and invalid-marker errors and the FTCA decoder errors.
A refusal returns the exact zero record and zero state. Erased and
Spent return the zero record with their respective states. Committed
returns a decoded value that belongs to the caller.

Use the NAND program transition on each portable FTCA layout to
check every prefix, acknowledgement and retry. Cross corrupt physical
shape, marker and programmed flags. Verify marker admission precedes
FTCA decoding and that committed bytes with invalid checksum or
reserved fields fail closed. Run both build lists, race, vet, tidy,
386, guided inputs and clean controls for moving the marker ahead of
payload durability and bypassing the authority decoder.

Mount will locate this page from the first checkpoint header. It
checks the actual bank, expected position, FTLC checksum and
checkpoint watermark before exposing the candidate to bank selection.
