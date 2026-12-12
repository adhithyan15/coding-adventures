# DB13b2 — Scan records through persisted B+ leaf links

Start at an explicit leaf and follow its next-page links in
order. The later range cursor will combine this with root
routing to locate its starting leaf.
[Leaf encoding](DB13a1-go-bplus-leaf-page.md) · [Point traversal](DB13b1-go-bplus-point-traversal.md)

Add the Go package `storage-bplus-leaf-chain-scan`.

```go
const (
    MaxScanLeaves = 64
    MaxScanEntries = 4096
)

func Scan(device blockdevicecontract.Device, layout storagepagelayout.Layout, first int64, limit int) ([]storagebplusleafpage.Entry, error)
```

Require `1 <= limit <= MaxScanEntries` with `ErrScanLimit`.
Open the pager and preserve its error. Start at the supplied
relative page ID. Check each page ID against earlier visits
before reading it, using `ErrLeafCycle` for a repeated visit.
Read then fully decode each page, preserving the first exact
pager or leaf error. If the call reaches 64 visits with an
unfollowed next link and room in the result, return
`ErrScanDepth`.

For each nonempty leaf after the first nonempty leaf, require
its first key to sort strictly after the previous nonempty
leaf's last key. Use unsigned lexicographic ordering and
`ErrLeafChainOrder` for an equal or decreasing key. Empty
leaves still consume a visit and leave the previous key
unchanged. Append up to the requested number of entries in
physical chain order. The fully decoded current page owns
their key and value buffers.

Stop as soon as the result fills or the link equals
`NoNextPage`. A successful empty scan returns nil entries.
A refusal returns nil entries, including when previous
leaves were already read. No writes or flushes occur. The
caller supplies a stable device image during the scan.

Compare exact reads and ordered results against a linear
model of a linked chain. Check empty leaves, the depth and
entry limits, a terminal link, a repeated page, failed block
reads, malformed later slots and equal or decreasing keys
across empty leaves. Exercise memory and HDD pages. Run
both build lists, coverage, race, vet, guided inputs and
clean mutation controls for ignoring a repeated page and
admitting equal keys across leaves.

## Local verification

The implementation is in `157d12b5b96`. A separate linear model
matched 1,152 decisions across 128 physical chain shapes and
nine result limits. It checked each selected read fault and
short block, cross-leaf equality after an empty page, cycles,
depth and detached output. Race and vet passed.

Both command lists passed at 100% statement coverage with race,
vet and tidy. The package passed 100,000 guided inputs and both
clean mutation controls. The build graph gained only the scan
package and its seven expected edges.
