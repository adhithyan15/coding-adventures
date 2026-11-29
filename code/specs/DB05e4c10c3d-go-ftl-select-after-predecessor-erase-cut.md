# DB05e4c10c3d — Select a NAND checkpoint after a predecessor erase cut

Cold discovery must be able to mount a validated successor when retirement
of its predecessor stopped partway through erasing the leading block. The
NAND protected reader reports an incomplete erase even when the cut has
already erased the first page. A zero-page cut leaves the old page bytes
intact and causes the same refusal.
[Bank selection](DB05e4c7-go-ftl-select-checkpoint-bank.md) ·
[Versioned bank reader](DB05e4c10c3c-go-ftl-read-versioned-checkpoint-bank.md)

Extend `ftl-checkpoint-bank-selection` with an opt-in versioned selection
entry point. Keep the existing `Select` behavior and typed errors.

```go
type LeadEraseObservation struct {
    CompletedErases uint64
    IncompleteErase bool
}

type ObserveLeadErase func(slot layout.Slot) (LeadEraseObservation, error)

func SelectVersioned(area layout.Layout, read reader.ReadPage, observe ObserveLeadErase) (reader.VersionedCandidate, error)
```

The callbacks describe the same stable physical media. `observe` reads the
actual block metadata for the supplied physical slot. The selector uses the
existing checked bank reservation and the first slot requested by the bank
reader. It makes no reads if that reservation or the protected reader is
invalid. Read A before B. A refusal aborts immediately unless it is the exact
`ftlmetadataslotreader.ErrIncompleteErase` returned by A's first physical
read and an observer was provided. Defer only that refusal so B can qualify.
If A qualified or is absent, the same leading-page rule applies to B.

For the deferred case, the opposite bank must independently qualify as v2,
including bank identity, checkpoint bytes, geometry and watermark fields as
checked by the bank reader. Its nonzero predecessor generation must equal its
generation minus one. Only then call `observe` once, with the failed bank's
exact first slot. Require `IncompleteErase` and equality between the actual
completed erase count and the successor's recorded predecessor lead count.
If either bank otherwise refuses, the opposite bank is absent or v1, or the
observation fails or differs, return the first original protected read
refusal and a zero candidate. Do not observe after a later-fragment failure
or after a wrapped or different error. An absent bank requires no observation.

When both banks qualify, preserve existing geometry, equal-generation and
mixed-watermark ordering. A sole qualified bank is selected as usual. The
observations neither authorize an erase nor run recovery effects. This step
assumes predecessor reclamation starts with its leading block. A later
adapter will supply real owned-media callbacks and verify replay of the
selected bank's suffix. Erase issuance and restart are separate steps.

Use both bank orientations, actual incomplete erase prefixes from zero to
the last unfinished page, a completed erase with lost acknowledgement,
and valid v1 and v2 counterparts. Include wrong erase count, observer
refusal, hard leading fault, later-block refusal, two incomplete banks,
geometry mismatch, equal generations, watermark regression and exact
read and observation order. Verify unchanged legacy results, both build
lists, race, vet, tidy, Linux/386, guided inputs and named controls for
ignoring wear, accepting v1 and deferring a later read failure.
