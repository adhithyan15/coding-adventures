# DB05d2b2c — Complete retirement against the current page map

The controller's copy operation revalidates a fresh immutable pair of
device and ledger values for every attempted move. Completion needs
the same pair. The caller supplies the block address, and the controller
derives occupancy from the admitted device state.

## DB05d2b2c1 — Observe live pages of a device block

Add a read-only method on the existing `ftl-nand-relocation.Device`.

```go
func (device Device) LivePagesInBlock(block int64) (int64, error)
```

Check configured device, erase-block profile, then address. Return
the existing geometry, profile and block errors with a zero count.
Take the existing page-map snapshot and count its `Live` slots over
the exact aligned block interval. The device already rejects an
unsettled reservation as invalid geometry. The count covers empty,
full, fenced, incomplete and active extents, including a zero erase
budget. Use the page map as the observable authority and keep all
earlier device values immutable.

Prove closed small geometries and exact boundary addresses with an
independent ownership oracle. Compare before-command and post-media
copy states, including spent prefixes, active sources, partially erased
blocks and all-ones pages. Verify that the count stays separate from
raw NAND bytes and marks. Run seeded and fuzz histories, clean-controlled
mutations for range and status classification, race and platform tests.

### DB05d2b2c1 verification

The Go model checked 12,104 block queries over 3,026 reachable
states and 8,192 seeded operations. An independent executable
checked 1,155,394 queries against complete snapshots and earlier
device values. A separate 128-page geometry covered a full
64-page block, a spent prefix and unacknowledged media
publication. Its signed endpoint queries matched the admitted
block error.

Both command lists ran on Linux at 96.8% statement coverage.
Race and vet, Linux/386 under QEMU and Windows/amd64 compile
passed. All 21 clean-controlled mutation witnesses passed,
along with 110,000 history fuzz inputs and a separate 30,000
input replay. Native Windows execution is pending.

## DB05d2b2c2 — Complete a block with exact current occupancy

Add the operation to `ftl-retirement-controller` above the observation.

```go
func Complete(device ftlnandrelocation.Device,
    ledger ftlallocationretirement.Ledger,
    block int64) (ftlallocationretirement.Ledger, error)
```

Return the successor immutable ledger or the earlier value with a typed
refusal. Reuse the same pair-geometry validation as `CopyNext`.
Check ledger configuration, then the device block width and count,
then address. Consult the current block disposition before applying
the observed live count through `Ledger.CompleteRetirement`. The
device is settled, so its reserved count is zero. Read-only device
occupancy is available for active and incompletely erased blocks.


The ledger retains its contract. It refuses a factory-bad or available
block, refuses a draining block that still owns a logical page, and
permits a repeated completion of a retired block when empty. Successful
completion preserves physical media and erase counts. A retained
retired ledger still fences the block when a later physical erase makes
its slots free again.

Exercise a full history with host writes, several independent retiring
blocks, partial and complete copy cuts, capacity refusal, final empty
occupancy, idempotent completion and reuse after an erase. Check exact
state, native bytes and earlier values after every transition. Keep
physical erase and durable mapping checkpoints as separate steps.

### DB05d2b2c2 verification

An independent executable matched 14,327 completion calls across
4,147 histories and 40,312 commands. It also compared 711,346
live-page observations and replayed a physical erase after retirement.
The erased block regained free physical slots, while the retained
ledger still excluded those slots from host allocation. An additional
67,314-command replay matched all 32,906 earlier copy calls using
the shared configuration and geometry check.

Both native command lists ran on Linux with 95.6% statement coverage,
race detection and vet. The two history fuzz targets each passed
110,000 inputs. All eight clean-controlled mutation witnesses passed.
Linux/386 execution under QEMU and Windows/amd64 test-binary compilation
passed. Native Windows execution remains pending.
