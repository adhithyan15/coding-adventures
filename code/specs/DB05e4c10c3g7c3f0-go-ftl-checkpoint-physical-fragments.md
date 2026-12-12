# DB05e4c10c3g7c3f0 — Assemble committed checkpoint fragments

Keep the physical fragment checks in one place as a second FTLC codec is
introduced. The existing reader can continue to validate the version-one
frame. A version-aware reader will use the same fragment checks and select
its codec after binding the assembled bytes to the bank authority.

Add one function to `ftl-metadata-checkpoint-fragments`.

```go
func UnpackFrame(frameBytes int64, pages []nandpageprogramcuts.PageState) ([]byte, error)
```

Extract the current physical checks and byte assembly from `Unpack` into
`UnpackFrame`. Preserve the existing minimum and maximum frame widths,
the page count check, and the order of checks for each page. A page must
have width 53, a consumed program opportunity, and a zero commit marker.
Unused bytes in the final payload must be erased. On physical refusal,
return nil bytes and the existing exact error. On success, return a fresh
slice containing the requested bytes in the supplied page order. The
caller supplies the frame length and checksums and interprets the frame.

`Unpack` calls the shared assembly function and then performs the original
version-one decode. Preserve all existing bytes, errors, and precedence
through that entry point. `Pack`, both recipes, and the module dependency
graph keep their existing behavior.

## Evidence

Compare physical assembly with independent byte slicing at every tail
alignment, including the minimum and maximum widths. Use actual NAND
program cuts and malformed page input to check every physical refusal,
cross-page precedence, and distinct output ownership. Include committed
bytes whose codec refuses the version or checksum. Rerun the current
fragment and consumer suites. Exercise guided inputs and a targeted
negative control for skipping physical admission. Run both build recipes,
race, vet, offline tidy, Linux/386, and compile the Windows AMD64 tests.
