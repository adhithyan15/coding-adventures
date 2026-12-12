# DB12d6c3 — Capture the three WAL frontier copies from a device

Read three disjoint, fixed-width frontier pages in a known checkpoint
epoch. Preserve the distinction between a malformed stored copy and
a physical device read failure.
[Quorum selection](DB12d6c2-go-wal-frontier-quorum.md) · [Page I/O](DB11b-go-page-io.md)

Add the Go package `storage-wal-frontier-capture`.

```go
func Validate(log, data, checkpoint, frontier storagepagelayout.Layout) error
func Capture(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout, epoch uint64) (storagewalfrontierquorum.Selection, error)
```

`Validate` first calls the existing WAL/checkpoint layout validation.
Preserve its exact first error. Validate the frontier layout and require
its geometry to match the log geometry, using the existing page I/O
geometry error. Require exactly three frontier pages, each occupying
the smallest whole number of logical blocks that can hold a frontier
frame. Refuse a different shape with `ErrFrontierShape`. Require the
frontier block interval to be disjoint from the log, data and checkpoint
intervals, with `ErrFrontierOverlap` on refusal. Adjacency is allowed.

`Capture` first validates the caller epoch against the portable nonzero
range, preserving the quorum package's `ErrEpoch`. Then validate all
layouts and open the frontier pager. Read physical copies 0, 1 and 2
in that order. A lower read or width refusal immediately returns the
zero selection and the exact error. Read only the frontier pages.
The caller has already selected the epoch and holds a stable device view.

A physical page embeds the frontier frame at byte zero. Any remaining
padding must be zero for the page to supply a vote. Pass the fixed
frame bytes to quorum selection when the padding matches. A page with
nonzero padding supplies no vote. Return the quorum result with its
original slot positions and typed refusal. This operation performs no
writes or flushes.

Cross frontier positions, minimal-block widths with and without padding,
overlap and adjacency on both edges, extreme geometries and validation
precedence. Run the capture on actual simulated HDD media. Inject each
physical read or width refusal under both a usable and a missing quorum.
Compare the exact physical read order and all returned positional votes.
Check one damaged copy, short pages, nonzero padding, wrong epochs and
bad generations. Run both lists, race, vet, tidy, 386, guided inputs and
controls for admitting nonzero padding or overlooking an overlap.
