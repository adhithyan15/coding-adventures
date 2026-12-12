# DB05e3b3h3d2a — Read the retained metadata window from a raw capture

A restart has raw NAND bytes before it has a rebuilt page map.
Read the reserved metadata stream directly from that capture so
the later recovery transitions can reconstruct mapping and erase
roles. Use the same append rules as the
[installed metadata window](DB05e3b3h3c5a-ftl-read-append-only-metadata-window.md).

Extend Go `ftl-metadata-device` with this raw entry point.

```go
func ReadCapturedMetadataWindow(
    media ftlnandrelocation.MediaObservation,
    layout ftlmetadatalayout.Layout,
    profile nandinservicereadfaults.Profile,
) (MetadataAppendWindow, error)
```

The caller supplies the ordered [physical capture](DB05e3b2a-ftl-physical-media-capture.md),
its durable reservation and the read profile. The inputs remain
stable during the call. Qualify the layout and compare its block
count and pages per block with the capture. Preserve the layout
refusal and use the existing `ErrGeometryMismatch` for a difference.
Check profile configuration and then exact profile geometry, using
the installed reader's refusal identities.

Traverse the metadata reservation in ascending block and page order.
Use the admitted [mixed physical reader](DB05e3b3g3b-ftl-protected-mixed-record-reader.md)
with the captured block, read profile and coordinates. It determines
readability, block and page shape, erase progress and the committed
frame. Share the append scan with the installed entry point, including
first-error precedence, spent pages, duplicate outcomes, detached
accepted observations and the first erased address. The entire valid
tail must be readable. Refusals return a zero window.

This scan uses the reserved positions from the capture before owner
replay. The later terminal image qualifier checks recovered owners
against the full media. The bytes and masks returned by the scan
belong to its result.

Compare the raw and installed window on matched real-media histories.
Exercise nonadjacent reserved blocks, read faults in an erased suffix,
malformed and incomplete metadata, duplicate frame retry, an earlier
sequence refusal before a later unavailable block, and malformed
layout/profile combinations. Retain prior snapshots and mutate returned
masks independently. Run both command lists, race, vet, guided inputs
and controlled failures for bypassing the shared scan or read profile.

## Local verification

The implementation is in `e45d0d584ed`. The independent raw capture
model matched the installed reader across 16,384 physical windows.
It found 181 successful windows, 16,203 exact refusals and 182 detached
masks. Ten crossed precedence and scoped-reading cases also passed.
The external caller passed race and vet.

Both command lists passed on Linux at 96.1% statement coverage with
race and vet. Module tidy, the 100,000-input guided parity campaign,
and the existing and new mutation controls passed. The exported
6,007 package records and 6,006 Linux recipes stayed byte-identical.
