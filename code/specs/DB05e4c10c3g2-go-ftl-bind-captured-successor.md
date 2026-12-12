# DB05e4c10c3g2 — Bind quiet checkpoint replacement to captured predecessor wear

Prepare a successor from the same physical image that selected its
predecessor. Record the predecessor's generation and the completed erase
count of its actual leading block.
[Captured mount](DB05e4c10c3g1-go-ftl-mount-captured-checkpoint.md) ·
[Quiet replacement](DB05e4c10c2-go-ftl-prepare-quiet-bank-replacement.md)

Extend `ftl-checkpoint-bank-replacement` with a versioned preparation.

```go
type Successor struct {
    Replacement
    Area                  checkpointlayout.Layout
    PredecessorGeneration uint64
    PredecessorLeadErases uint64
}

func PrepareCapturedSuccessor(media relocation.MediaObservation,
    metadata metadatalayout.Layout, profile readfaults.Profile,
    bankA, bankB []int64) (Successor, error)
```

Mount one versioned checkpoint from the supplied physical capture.
Apply the existing quiet preparation to its mounted state and the same
media, preserving the first lower refusal. Derive the selected bank's
leading coordinate from the mounted layout and bound checkpoint length.
Read its completed erase count from that captured block. Use the selected
authority's generation as the predecessor generation. Return the exact
opposite bank, next generation and detached snapshot from quiet
preparation along with those bound fields. Preserve the established
legacy `Prepare` behavior. Refusals return a zero Successor.

The caller keeps one captured image stable during the call. This step
prepares only the successor. The guarded publisher separately checks
every target page before programming. Cold discovery may mount a newer
bank when its predecessor erase remains incomplete. Quiet replacement
still refuses an unsettled erase in that capture.

Cross both bank orientations and deliberately different wear on the
leading, later and alternate blocks. Check exact successor generation
and physical wear, both authority versions, lost erase acknowledgement,
unsettled partial erases, mounted geometry and unreadable owners. Verify
detached results and unchanged captured images. Run both lists, race,
vet, tidy, 386, guided inputs and controls for using the wrong bank or
using guessed wear instead of captured wear.
