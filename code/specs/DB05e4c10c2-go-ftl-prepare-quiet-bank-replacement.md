# DB05e4c10c2 — Prepare a quiet replacement NAND checkpoint

Check that a mounted snapshot no longer needs any current erase intent
from its suffix. Prepare the exact next generation and alternate bank
from the mounted state and the same protected physical capture.
[Mounted evidence](DB05e4c10c1-go-ftl-mounted-checkpoint-evidence.md) ·
[Quiet capture](DB05e4b4-go-ftl-capture-quiet-checkpoint.md)

Add Go `ftl-checkpoint-bank-replacement`.

```go
type Replacement struct {
    Target     layout.Bank
    Generation uint64
    Snapshot   checkpoint.Record
}

func Prepare(mounted mount.State, media ftlnandrelocation.MediaObservation,
    metadata ftlmetadatalayout.Layout, profile nandinservicereadfaults.Profile) (Replacement, error)
```

The caller supplies a successful `Mount` result from the same raw image,
metadata partition and read profile and keeps them stable. The physical
publisher will hold that common interval from capture through program.
This operation reads the supplied evidence and performs no I/O.

Use `ftlterminalowner.QualifyImage` with the mounted owners to establish
the current physical image and page ownership. Preserve its first exact
refusal. Require the mounted logical and physical counts to match this
capture. Reject an unreadable current owner with the existing unsettled
owner error. Verify that the old authority denotes either bank and a
nonzero generation. Refuse an incomplete erase with the existing quiet
checkpoint error. Validate suffix intent targets against the physical
block count and metadata reservation. Refuse a future erase generation
with the existing future-generation error. Refuse an intent for its
target's current generation with the existing quiet checkpoint error.
An intent for an earlier erase generation is settled. When the returned
`Last` is the checkpoint's own observation and it is an intent, check
it first. Check suffix intents in their physical order.

Refuse the maximum generation with a named exhaustion error. Return the
opposite bank and the selected generation plus one. Copy the mounted
dimensions, owners and current exact last record into the next snapshot,
with independently owned owner and intent arrays. Use the checkpoint
codec to admit this snapshot. Refusals return the zero Replacement.
The program layer checks every page of the target bank for erase state
before using this result.

Cross both bank orientations, current, future and completed erase
generations, malformed targets, interrupted data erases, faulted owners,
empty histories and maximum generations. Replay the prepared snapshot
and prove the next mixed retry retains exact identity. Compare the raw
input and prior mount byte for byte before and after the operation.
Run both lists, race, vet, tidy, 386, guided cases and named controls
for discarding live erase authority or using the same bank.
