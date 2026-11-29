# DB05e4c10b — Program an erased NAND checkpoint bank

Execute a guarded publication plan on one erased bank. The older bank
continues to supply the mounted snapshot until all new fragments and the
new authority reach media. [Publication plan](DB05e4c10a-go-ftl-plan-checkpoint-publication.md) ·
[Bank selection](DB05e4c7-go-ftl-select-checkpoint-bank.md)

Add Go `ftl-checkpoint-bank-publish`.

```go
type ProgramPage func(layout.Slot, [53]byte) (acknowledged bool, err error)

type Receipt struct {
    Attempted    int
    Acknowledged int
}

func Publish(area layout.Layout, bank layout.Bank, generation uint64,
    snapshot checkpoint.Record, suffixSlots int64,
    read bankreader.ReadPage, program ProgramPage) (Receipt, error)
```

Call `Compose` before accessing media and preserve its exact error. Use
the first fragment's declared length and the layout's full suffix
capacity to enumerate the entire target bank. Admit the reader and then
the programmer with separate nil-callback errors. Check every target
page in physical order through the existing guarded page envelope.
Preserve read and malformed-envelope errors. A valid programmed page
returns `ErrBankNotErased` even if its bytes remain all ones. An old
page can sit beyond the requested suffix and still invalidate the target
because the mount scans the complete suffix. Stop at the first refusal.
Before the first program call, every refusal returns the zero receipt.

Issue exactly the planned writes in order. Pass each fixed-width payload
by value. Increment `Attempted` immediately before the program callback.
Preserve its exact error and stop. A clean acknowledgement increments
`Acknowledged`. A missing acknowledgement returns `ErrProgramUnacknowledged`
and stops. All acknowledged writes include authority with the last one.
After any unsuccessful attempt the caller must inspect media for the
durable result. An unacknowledged authority may already be durable. The
routine programs neither the other bank nor the suffix and performs no
erases. The caller holds exclusive media access across preflight and
programming, and supplies the snapshot and generation admitted for this
publication. The next composition step verifies that admission against
the mounted generation and replay cursor.

Use both bank orientations and multiple checkpoint widths on the actual
NAND transition model. Inject read and occupied-page refusals before,
at and beyond each planned coordinate, including pages beyond the
reserved suffix. Compare exact program bytes, read and write traces and
whole-device images against an independent model. Cross before-accept,
every partial prefix, media-complete without acknowledgement and clean
completion at each program boundary. Run the actual bank selector and
mount against every resulting image and check the selected generation.
Run both Go lists, race, vet, tidy, Linux/386, guided inputs and named
controls for writing before preflight and advancing after a lost
acknowledgement.
