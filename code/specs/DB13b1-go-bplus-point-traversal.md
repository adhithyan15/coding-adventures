# DB13b1 — Look up a key from a persisted B+ root page

Follow persisted child page IDs from a caller-supplied root to
one leaf. Keep lookup separate from the later root catalog,
modifications and transaction rules.
[Per-page search](DB13a3-go-bplus-page-search.md) · [Page I/O](DB11b-go-page-io.md)

Add the Go package `storage-bplus-point-traversal`.

```go
const MaxTraversalPages = 64

func Lookup(device blockdevicecontract.Device, layout storagepagelayout.Layout, root int64, key []byte) (value []byte, present bool, err error)
```

Open the pager with the supplied layout and device. Preserve its
error. Begin at the root page ID relative to that reservation.
For each step, check the earlier visited IDs for the same page.
Return `ErrPageCycle` on repetition and issue no repeated read.
Read the page through the pager, preserving its error.

Use the canonical slotted codec to examine slot zero. Preserve
the codec's error. Require a live slot with at least four bytes
of content and a recognized marker, using `ErrNodeKind`.
For `DBBI`, use the internal page route and continue with its
child ID. For `DBBL`, use the leaf lookup and return its result.
The typed search owns the format version, full header and record
checks. Preserve its first error. Following a child outside the
reservation returns the pager's page ID error before a block
read. An internal page at the visit limit may finish validation.
Then return `ErrTraversalDepth` before attempting a further visit.

A failure returns nil and false with its error. A miss returns
nil and false with nil error. An empty stored value is present.
A hit returns owned value bytes. An empty query key is allowed.
The call reads only the chosen route and performs no writes or
flushes. The caller supplies a stable device image during lookup.

Compare bounded traversals with a reference tree of named
pages and linear routing. Check root leaves, separator equality,
proper prefixes, siblings untouched, missing keys, child bounds,
cycles and the exact depth limit. Inject read faults by physical
position, compare returned effects, and exercise actual memory
and HDD backing devices. Run both build lists, coverage, race,
vet, guided inputs and clean mutation controls for ignoring a
cycle and choosing the wrong child.

## Local verification

The implementation is in `2abe9d20946`. An independent caller
matched 6,400 physical decisions across all single-byte keys
and every fault position in the selected path. It checked
typed dispatch, cycles before repeated reads, and the exact
64th-page depth precedence. It also verified detached values
and passed race, vet and emulated Linux/386.

Both command lists passed at 100% statement coverage with race,
vet and tidy. The package passed 100,000 guided inputs and both
clean mutation controls. Build discovery added only the traversal
package and its nine expected edges.
