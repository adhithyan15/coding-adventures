# DB05e3b3h3d2b2 — Prepare the settled page map from a raw capture

Compose raw metadata admission, mapping replay, terminal owner checks
and erase-role binding before enabling operations on a restarted
device.
[Raw metadata window](DB05e3b3h3d2a-ftl-read-captured-metadata-window.md) · [Mapping projection](DB05e3b3h3d2b1-ftl-replay-mapping-projection.md)

Extend Go `ftl-metadata-device` with one pure operation.

```go
type PreparedRecovery struct {
    PageMap ftlpagemap.Snapshot
    Window  MetadataAppendWindow
}

func PrepareCapturedRecovery(
    media ftlnandrelocation.MediaObservation,
    layout ftlmetadatalayout.Layout,
    profile nandinservicereadfaults.Profile,
) (PreparedRecovery, error)
```

The caller keeps the raw capture, layout and profile stable during the
call. Return a zero preparation on any refusal. Check the following
stages in order and preserve each lower error.

1. Read the complete reserved metadata window. Project mapping records
   in accepted order with their original sequences. Replay them against
   the logical and physical page counts represented by the capture.
2. Qualify the full terminal image and current owners. In this first
   restart profile refuse a surviving unreadable owner with
   `ErrUnsettledOwner` and its logical address. The later loss step
   must publish a disposition before reopening such a device.
3. Bind the full interrupted erase set to the accepted window. Use
   the raw capture's block count, pages per block and erase ceiling.
4. Build a settled page-map snapshot. Initialize every logical entry
   to unowned and assign each qualified owner to its actual physical
   page. On completed blocks the program marker distinguishes free
   and stale unowned pages. A programmed reserved metadata page is
   stale in the raw map, and an erased metadata page is free. The
   layout still reserves both. On incomplete blocks copy the
   recovered free and stale roles in exact physical order. Use the
   admitted page-map restore checks on the resulting snapshot.

All returned arrays belong to the preparation. The window keeps its
accepted observations, metadata provenance, replay cursor and append
position. The next recovery step installs the map and physical image
together and carries the reservation and permanent-read exclusions
forward. It checks both before making allocation or erase available.

Compare the result with independently created captures for mixed
history, superseded owners, loss and physical reuse, metadata
programs, incomplete erase, and an unacknowledged completed erase.
Check first refusals and retain the input while changing returned
roles and intent masks. Include a currently unreadable owner and a
later history that durably releases it. Run both lists, coverage,
race, vet, guided histories and clean controls for deriving stale
roles from a cut marker and discarding the logical-to-physical map.

## Local verification

The implementation is in `f1d6bc5a72b`. An independent caller checked
336 real raw histories. All 224 accepted maps reopened byte-identical
media and preserved the expected logical ownership. The other 112
histories returned the unreadable-owner refusal. The caller included
mixed sequence ranks, loss, data reuse, interrupted erases, metadata
roles and detached results. Race and vet passed.

Both command lists passed at 95.7% statement coverage with race and
vet. Module tidy, 100,000 guided histories and all 44 mutation
controls passed. Only the three expected replay and terminal-owner
edges were added to the metadata device's build graph. All 6,010
Linux recipes stayed byte-identical.
