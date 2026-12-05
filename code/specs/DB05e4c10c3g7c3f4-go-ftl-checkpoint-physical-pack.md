# DB05e4c10c3g7c3f4 — Frame checkpoint bytes for NAND programming

Make the physical fragmentation step reusable when a writer has selected
and validated an FTLC version. The existing writer still uses the
version-one codec before preparing its pages.
[Physical assembly](DB05e4c10c3g7c3f0-go-ftl-checkpoint-physical-fragments.md) · [Original fragmentation](DB05e4c2-go-ftl-checkpoint-fragments.md)

## Native boundary

Add one operation to `ftl-metadata-checkpoint-fragments`.

```go
func PackFrame(frame []byte) ([][SlotSize]byte, error)
```

Admit the same bounded frame sizes as `UnpackFrame`. A short or
oversized frame returns nil and the existing exact `ErrFrameWidth`.
Divide admitted bytes into consecutive 52-byte payloads. Fill remaining
bytes of the final payload with the erased value `0xff` and set every
page's terminal marker to zero. Return owned 53-byte page images in
input order. The writer supplies its already-validated bytes and keeps
them stable through the call.

Share the established width check with physical assembly where it keeps
the code small. Have `Pack` apply its exact existing version-one decoder
first, then call the shared physical packaging step. Preserve its exact
errors, output bytes, and ordering. Both public packers compute images.
The publication step owns NAND program attempts and authority activation.

## Evidence

Compare detached payload bytes and terminal markers with independent
slicing at every admitted width and every final alignment. Check short,
oversized and malformed committed bytes with both packers, legacy
typed round trips, canonical v2 physical framing, and the exact legacy
error when given an FTLC v2 image. For representative one-page and
many-page frames apply actual NAND program cuts, including consumed
zero, all strict prefixes across a terminal marker, lost acknowledgement,
and acknowledged programming. Check recovery through `UnpackFrame`
and preserve legacy reader behavior. Keep named mutation controls for
changing the commit marker and corrupting erased tail padding. Rerun
both recipes, offline tidy, race, vet, guided inputs, consumer suites,
Linux/386, and Windows AMD64 compilation.
