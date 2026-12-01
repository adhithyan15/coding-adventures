# DB05e4c9b — Scan the mixed log after a selected checkpoint

Read the selected bank's physical log slots after its authority.
Resume at the checkpoint's exact mixed-record cursor. A spent page
uses space without advancing the sequence. Keep the first erased
slot for the next append and detect any later programmed page.
[Suffix capacity](DB05e4c8-go-ftl-checkpoint-suffix-capacity.md) · [Append transition](DB05e4c9a-go-ftl-metadata-append-prefix.md)

Add Go `ftl-checkpoint-suffix-scan`.

```go
type Result struct {
    Cursor   replay.Cursor
    Accepted []recordslot.Observation
    Next     layout.Slot
    HasNext  bool
}
func Scan(plan layout.Layout, bank layout.Bank, frameBytes int64,
    initial replay.Cursor, read bankreader.ReadPage) (Result, error)
```

First qualify the layout, bank and frame width with SuffixCapacity.
Reserve exactly that many suffix slots. Refuse a nil reader with a
named error. An empty suffix succeeds with the supplied initial
cursor, a nil Accepted slice and no next coordinate.

Read every planned suffix page once in increasing physical order
until a refusal. Admit its exact envelope and record through the
existing physical decoder, then advance the shared append-prefix
transition. Capture the coordinate of the first erased page once.
Collect only newly accepted records and preserve their order.
The decoder detaches any retained slices, so the callback can reuse
its buffer for the next page. Exact retries consume their slots and
leave the committed list and cursor identity unchanged.

Return a zero result and the exact lower error on an I/O, framing,
hole or sequence refusal. A full valid suffix has no next slot.
Issue no writes and leave protected checkpoint and authority pages
unread. The caller supplies the cursor restored from the selected
checkpoint.

Compare physical read traces and replay results across independent
real NAND scenarios. Use both banks, interleaved reserved blocks,
zero and full capacity, every cut class, exact retry, mixed-family
gap, an erased hole followed by a spent or committed page and read
errors at every position. Run both build lists, race, vet, tidy, 386,
guided inputs and clean controls for scanning into the checkpoint
or ignoring a programmed page after the erased boundary.
