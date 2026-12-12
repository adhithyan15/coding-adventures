# DB05e3b3g3a — Capture one readable protected metadata page

Divide the protected read from the record decoder. The existing slot
reader qualifies a block and page position against the read-fault profile
before decoding a mapping record. Share that physical admission with a
new detached raw observation.
[Physical slot envelope](DB05e3b3g1-ftl-metadata-slot-envelope.md) · [Mixed record slot](DB05e3b3g2-ftl-mixed-metadata-record-slot.md)

In `ftl-metadata-slot-reader`, expose the raw observation beside the
existing mapping reader.

```go
type RawSlot struct {
    Block           int64
    Page            int64
    CompletedErases uint64
    Bytes           [ftlmappingrecord.FrameSize + 1]byte
    Programmed      bool
}

func ObserveRawSlot(block nandblockerasecuts.Block,
    profile nandinservicereadfaults.Profile, blockIndex, pageIndex int64) (RawSlot, error)
```

Check a configured fault profile, block and page ordinals, read-fault
status, observed block width, completed-erase range, and the incomplete
flag in the existing order. Require exactly 53 bytes in the selected
page before copying into the fixed array. Forward the typed error at
each failed check and return the zero observation. A successful raw
observation owns its page bytes and retains the selected marker,
coordinates and completed-erase count.

Reuse the physical admission in `ObserveSlot` and preserve the original
mapping-record outcomes and error identities. The raw method admits
width-correct bytes and marker values as observed. The envelope and
record decoders interpret them after the physical read. The caller
keeps the input block stable during each call.

Compare the existing mapping reader before and after the refactor.
Enumerate small geometries, signed coordinate extrema, every read-fault
outcome, malformed observed block widths, incomplete erases, count
boundaries, and selected-page widths around 53. Exercise unreadable
pages that contain valid frames and readable pages with damaged
markers. Check detachment, typed multiple-fault precedence, native
builds, race, vet and bounded guided fuzz. A controlled mutant that
allows reads through a fault must fail its intended assertion.

## Local evidence

Commit `01e1199fe69` matched 882,000 independent typed physical
decisions and original-reader comparisons. The matrix admitted 612 raw
reads and crossed signed coordinates, unavailable masks, geometry,
erase counts and incomplete state. Another 512 marker and terminal
combinations preserved raw bytes and matched the original mapping reader.
The comparison checked detachment in both directions.

The emitted recipe passed with 100% statement coverage, race and vet in
a fresh path with spaces. The existing `ftl-metadata-device` caller
passed, as did 30,000 guided raw-block inputs and 30,000 guided history
inputs. The clean baseline and all five named mutation controls passed.
All 5,994 graph rows and 5,993 recipes were byte-identical.
