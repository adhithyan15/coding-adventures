# DB05e2b1 — Observe one readable NAND metadata slot

Compose the isolated slot classifier with the physical block's completed
and incomplete erase evidence and the in-service read-fault profile.
Use a detached block supplied by the caller. A successful observation
links one slot to the named block, page ordinal and erase generation.
[Metadata page](DB05e2a-ftl-mapping-record-page.md) · [Block erase model](DB04d-nand-block-erase-cuts.md) · [Read faults](DB05d2c2-nand-in-service-read-faults.md)

```go
type Observation struct {
    Block           int64
    Page            int64
    CompletedErases uint64
    State           ftlmappingrecordpage.SlotState
    Record          ftlmappingrecord.Record
}

func ObserveSlot(block nandblockerasecuts.Block,
    profile nandinservicereadfaults.Profile,
    blockIndex, pageIndex int64) (Observation, error)
```

Implement `ftl-metadata-slot-reader` in Go. Validate the fault profile's
configuration and the signed block and page bounds before narrowing.
Forward its `ErrUnconfigured`, `ErrBlock`, `ErrPage`, or
`ErrBlockUnavailable` in that order. Use the existing profile check to
confirm that a bounded slot is readable before examining block contents.
After that, require the supplied block page count to match the profile
width or return `ErrGeometryMismatch`. Require the completed erase
count within the record codec's range or return the existing
`nandblockerasecuts.ErrInvalidEraseCount`. Refuse an incomplete erase
with `ErrIncompleteErase` even when a suffix page retains a complete
record and terminal marker.

Inspect the selected page with the admitted slot classifier. Forward
its typed errors. Each refusal returns a zero observation. An accepted
observation contains the given coordinates and current completed erase
count, plus the exact `Erased`, `Spent`, or `Committed` classification.
The record is present as a scalar in the `Committed` state. The other
states carry the zero record. Resolve the selected page only. Later
calls can inspect the other pages. The input block and profile remain
observable as values across every call.

Compare all outcomes with an independent block and status oracle.
Exercise signed 64-bit extremes, end of maximum geometry, zero values,
width mismatch, high erase count, unreadable blocks containing valid
metadata, partial erase with a still-valid suffix record, and complete
erase lost before reply. Check one replacement record at the same
coordinates in the next erase generation. Exercise retained blocks
and wrong geometry and shape precedence, both native command lists,
fixed fuzz, named mutation controls, race, vet and architecture checks.

The next adapter will obtain each detached block from a protected
metadata region and pair the fault profile with the same device. Its
observations will then feed the durable replay layer.

## Lower-layer preflight

The block erase runtime at SHA-256
`3fa29ef4411048cd8a01b4228314aaa542c3306b175c790cb87c049a9629a4ad`
matched all 564 observations across widths 1, 2, 17 and 256, including
all partial prefixes and completed retries. Every partial erase kept a
complete terminal marker in the remaining suffix while setting the
incomplete flag. A completed erase advanced the count with or without
a caller acknowledgement. The fault profile runtime at SHA-256
`f0397fdb9337b3165cbc7e132efa10e43a503238da9482d96b9fba546bab4273`
confirmed readable and unreadable snapshots at the last block and page
bounds with the existing typed validation order.

## Go verification

The independent model matched 96,768 observations across validated
and malformed inputs. It found 360 accepted observations and matched
96,408 exact typed refusals. The same-address replay covered a retained
record, an incomplete erase with a valid suffix, a full erase before
acknowledgement, and a replacement in the next completed generation.
The runtime SHA-256 is
`bdb580f666880929cdfd1d9edfb01c00ddd20dd589dba18fa48ecc9f463ad067`.

Native seeded tests compared 2,048 observations, including 905 accepted
and 1,143 refused. Both command lists passed with 100% statement coverage,
race and vet on Linux. The raw-block and read-history fuzz campaigns each
passed 100,000 inputs. All four clean-controlled mutation assertions
failed on their modified version. Linux/386 tests passed in QEMU and the
Windows/amd64 test binary compiled. Native Windows execution remains
pending.

The emitted recipe passed from a clean path with spaces. The 5,968
package nodes and 5,967 Linux recipes add only this package and its
commands, with the five admitted dependencies in the manifest.
