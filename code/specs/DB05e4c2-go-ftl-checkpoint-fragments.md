# DB05e4c2 — Pack one checkpoint into protected NAND pages

The checkpoint can span several metadata pages. Keep each fragment's
commit marker after its payload so a program cut leaves a missing or
spent fragment. The separate authority record will publish the whole
bank after this item establishes how to read its contents.
[Checkpoint frame](DB05e4b5-go-ftl-checkpoint-frame.md) · [Bank capacity](DB05e4c1-go-ftl-checkpoint-bank-capacity.md) · [NAND program cuts](DB04b1-nand-page-program-cuts-go.md)

Add Go `ftl-metadata-checkpoint-fragments`.

```go
const SlotSize = 53

func Pack(frame []byte) ([][SlotSize]byte, error)
func Unpack(frameBytes int64, pages []nandpageprogramcuts.PageState) ([]byte, error)
```

Pack admits the complete FTLC frame with the existing decoder. Split
its bytes into ascending 52-byte chunks. Each physical page contains
one chunk, erased-value padding `ff` through byte 51, then a zero
commit marker at byte 52. Return detached pages and preserve the
decoder's exact error on a malformed input. Pack issues no program
commands.

Unpack first checks the requested frame width against the codec bound,
then requires exactly the ceiling of frame bytes divided by 52 input
pages. Check each page in input order. Its width is exactly 53 bytes,
its programmed flag is true and its marker is zero. The final page's
unused bytes are all `ff`. Preserve distinct errors for invalid frame
width, page count, page width, uncommitted fragment and padding. After
these checks, assemble exactly the requested bytes and admit the
complete frame through the existing FTLC decoder. Preserve its exact
error and return nil bytes on a refusal. Return a fresh frame on
success. An authority reader supplies the intended frame length and
coordinates. Unpack checks the contents of that selected bank.

Use the real NAND program transition to cut before acceptance, at
each byte prefix, after durable programming and after acknowledgement.
Verify missing or spent fragments refuse and equivalent bytes after a
lost acknowledgement decode exactly. Include reordered, duplicated
and substituted pages, noncanonical tail padding, missing or extra
pages, and minimum-to-maximum FTLC sizes. Compare complete fragment
layouts against a byte-slicing model. Run both build lists, race, vet,
tidy, 386, guided inputs and clean controls for bypassing a fragment
marker and ignoring the final tail.
