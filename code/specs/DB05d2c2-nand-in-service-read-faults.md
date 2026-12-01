# DB05d2c2 — Record in-service unreadable NAND blocks

Model a block that becomes permanently unreadable after configuration.
Keep the failure state independent of the factory-defect table and the
allocation-retirement ledger. A media layer can report a permanent read
failure while an upper layer still has a logical value mapped there.

Implement `code/packages/go/nand-in-service-read-faults` using the standard
library. Use the same bounded geometry as [DB04c2](DB04c2-nand-factory-bad-blocks.md).

```go
func New(blocks, pagesPerBlock int) (Profile, error)
func (p Profile) Geometry() (blocks, pagesPerBlock int)
func (p Profile) MarkUnavailable(block int) (Profile, error)
func (p Profile) CheckRead(block, page int) error
func (p Profile) UnavailableBlocks() []int
```

A profile starts with 1 to 1,024 blocks, 1 to 256 pages per block,
and every block readable. Invalid geometry returns the zero profile
and `ErrGeometry`. `Geometry` returns the configured dimensions or
two zeroes for an unconfigured profile. The zero profile returns `ErrUnconfigured` from
`MarkUnavailable` and `CheckRead`. For a configured profile,
`MarkUnavailable` checks the block and returns `ErrBlock` and the
previous value on refusal. A newly marked block is unavailable in the
successor. Repeated marking is idempotent. Keep earlier profiles
observable and immutable.

`CheckRead` checks configuration, block and page in that order. A
valid address in a marked block returns `ErrBlockUnavailable`. A
valid address in another block returns nil. Preserve the marked set
on every observation. The sorted unavailable block list is detached
from the profile and empty for a zero profile. Use exact sentinel
identity for errors, including `ErrPage` for a page outside the block.

The profile changes read admission only. Every marked block stays
unavailable for that profile's lifetime. The next slice will consult
this profile at the physical location returned by
[DB05d2c1](DB05d2c1-ftl-current-logical-location.md). Logical value
ownership, replacement writes, recovery and allocator fencing each
retain their separate transition contracts.

Enumerate all reachable masks up to four blocks and check every valid
and neighboring invalid address after marks and retries. Exercise the
minimum and maximum geometry, invalid signed endpoints, detached
sorted lists, and preservation of every retained earlier profile.
Compare bounded generated histories to a separate set-membership
model. Test clean-controlled mutations for irregular block index,
dropped last-block failure, aliasing a prior profile and address
precedence. Run both command lists, coverage, fuzzing, race, vet,
Linux/386 emulation and Windows cross-compilation.

## Local verification

A separate client matched 50,452 mark attempts, 153,080 state and
sorted-list observations, and 952,961 address decisions. It kept the
same earlier profiles through invalid, repeated and independent
block marks, and checked all addresses in a 1,024-by-256 profile.

Both command lists ran on Linux with 100% statement coverage, race
and vet. Native tests checked all masks through four blocks and
5,000 seeded histories of 40 commands. The 21-second fuzz campaign
completed 152,998 executions. All four clean-controlled mutations
failed their intended witnesses. Linux/386 under QEMU and
Windows/amd64 cross-compilation passed. Native Windows execution
remains pending.
