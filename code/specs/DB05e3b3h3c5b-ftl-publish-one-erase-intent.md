# DB05e3b3h3c5b — Publish or reuse one pending erase intent

Use the [installed append-only window](DB05e3b3h3c5a-ftl-read-append-only-metadata-window.md)
to keep one durable authority for each data block and completed-erase
generation. A lost program acknowledgement can leave the intended
record committed. The next call recovers that authority from the
device and verifies its roles before reuse.

Add this transition to Go `ftl-metadata-device`.

```go
type EraseIntentPublication struct {
    Metadata MetadataSlotAddress
    Sequence uint64
    Durable  bool
    Reused   bool
    Program  ftlnandrelocation.UnownedProgramReceipt
}

func PublishDataEraseIntent(
    device ftlnandrelocation.Device,
    layout ftlmetadatalayout.Layout,
    ledger ftlallocationretirement.Ledger,
    profile nandinservicereadfaults.Profile,
    block int64,
    cut ftlnandrelocation.Cut,
) (ftlnandrelocation.Device, EraseIntentPublication, error)
```

Apply the fenced erase target policy first. Read the full installed
append-only window, then observe the target block's current generation
from that same device. Use the
[unique selector](DB05e3b3h3b-ftl-select-unique-erase-intent.md)
for this target and generation. Preserve each lower error except the
selector's missing-intent result, which enters the publication path.

For one match, capture the current roles at the selected sequence
and compare to the actual admitted record with
[the exact intent comparison](DB05e3b3h3c3-ftl-match-current-erase-intent.md).
Return the original device, the selected metadata address and sequence,
`Durable` and `Reused` set, and a zero program receipt. This path has
no program command, so the supplied cut is unused. Ambiguity or a
stale role capture refuses the operation and writes no new record.

For a missing match, take sequence one after an empty cursor or its
successor otherwise. The scan starts at one and the admitted window
fits in the bounded reservation. Capture current roles at that
sequence. Return `ErrMetadataWindowFull` if there is no erased slot.
Otherwise [program the exact intent](DB05e3b3h3c2-ftl-program-protected-erase-intent-slot.md)
at that slot with the supplied cut. Return the resulting device,
metadata address, sequence and exact program receipt with `Reused`
clear. Set `Durable` after the after-media or complete cut. Before
acceptance leaves the slot reusable. A spent prefix consumes the
slot and leaves the sequence available to author a later record.
Refusals return the supplied device and a zero publication.

Test every cut and retry on real device snapshots. Verify full windows,
physical slot and marker ownership, a lost acknowledgement followed
by reuse, a retired or ineligible target, an earlier generation
record followed by a fresh intent, ambiguous and stale roles, and
sequences already advanced by mapping records. Mount successive
device values through the installed scanner and pass the recovered
unique window to the fenced erase. Check exact precedence and
unchanged refused devices with independent, guided, race, vet and
mutation evidence. Durable cancellation and generation retirement
of metadata records have their own transitions.


## Local verification

The implementation is in `bce3317d119`. An independent model matched
3,136 first publications and restored-device retries across every
program cut and nonempty stale mask on blocks of two through five
pages. It checked the exact program receipt and physical page map,
slot consumption, lost-acknowledgement reuse and stale-role refusal.
The caller passed race and vet.

The emitted native recipe passed at 95.8% statement coverage with
race and vet. Both command lists ran on Linux, and module tidy passed.
The guided campaign passed 100,000 executions. All retained controls
and five publication controls detected their expected differences.
The 6,005 graph rows and 6,004 emitted Linux recipe rows were
byte-identical to the previous export.
