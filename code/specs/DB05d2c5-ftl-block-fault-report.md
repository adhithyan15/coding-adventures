# DB05d2c5 — Report current logical values affected by a block fault

Use the metadata inventory in
[DB05d2c4](DB05d2c4-ftl-block-owner-inventory.md) to report the logical
values affected by a permanent in-service read fault. Add this
operation to the existing `go/ftl-read-faults` package.

```go
type BlockFaultReport struct {
    Unavailable bool
    Owners      []UnavailableOwner
}

func ReportBlock(device ftlnandrelocation.Device,
    profile nandinservicereadfaults.Profile,
    block int64) (BlockFaultReport, error)
```

Reuse `Read`'s paired geometry check. Validate the configured fault
profile, device block geometry and signed block address in that
order. Return the zero report and the matching typed refusal on an
invalid call. Use `ErrInvalidBlockIndex` from relocation for a
bad block, and validate it before converting to the profile's native
`int` coordinate.

A readable block yields the zero report. For an unavailable block,
set `Unavailable` and include only the current owners of that block.
The owners carry the same logical and physical IDs as the typed read
error. Return them in ascending logical order in independently owned
storage. An unavailable block with no current owners still has
`Unavailable` set.

The report uses metadata and never reads the affected payloads.
After an interrupted replacement, the report still identifies the
old owner. Media-ready publication removes that owner from the old
block's report, including when a receipt was lost. Retained earlier
devices and fault profiles remain observable.

Verify all masks and mappings in bounded small geometries, exact
signed endpoint and geometry precedence, lost versus empty blocks,
protected earlier reports, independent histories and clean mutants.
Check each unavailable owner against the public typed `Read` result.
Run both command lists, race, vet, fuzz, Linux/386 emulation and
Windows compilation. Recording a disposition and releasing an
unreadable block are later operations with their own identity and
recovery checks.

## Local verification

An independent replay matched 4,328,184 report calls, 179,448
owner identities against typed reads, 128,028 detached result
rereads and 572,011 unavailable empty reports. A separate maximum
64-owner block matched exact reports across retained profiles,
partial replacement and media completion before acknowledgement.

Both build command lists passed on Linux, with race and vet.
The native suite covered four masks and five write cuts, 256 seeded
48-operation histories, 100,000 fuzz inputs and all eight mutation
controls. The targeted Linux/386 tests passed under emulation. The
Windows amd64 test binary compiled.

Statement coverage was 92.7%. The three untaken statements forward
unexpected dependency failures. The admitted geometry and signed
address checks restrict page zero to a valid read-fault coordinate.
A configured relocation device with those same block dimensions
accepts its validated block inventory query. The default `Read`
forwarding branch is likewise outside the admitted profile outcomes.
