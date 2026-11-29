# DB05e4c10c3g7c1 — Encode a checkpoint lead erase intent

Define the wire frame for the durable evidence a cold checkpoint-lead
retry needs. The frame stores the selected successor and the displaced
lead's exact wear and pre-erase roles. The ordinary data-erase frame
keeps its existing format and target rules.
[Data erase intent](DB05e3b3f-ftl-erase-intent-frame.md)

## Native boundary

Add the pure Go package `ftl-checkpoint-lead-erase-intent-record` using
the standard library.

```go
const FrameSize = 52

type Record struct {
    Bank                 uint8
    Block                int64
    Sequence             uint64
    SuccessorGeneration  uint64
    PriorCompletedErases uint64
    Stale                []bool
}

func Encode(record Record) ([FrameSize]byte, error)
func Decode(frame []byte) (Record, error)
```

Bank is 0 or 1, block is in 0 through 127, and Stale has 1 through
128 ordered roles with at least one true entry. True is Stale and
false is Free. The mixed sequence is nonzero and the successor
generation is at least 2. Both admit the full unsigned 64-bit upper
range. The immediate predecessor generation is successor generation
minus one under the V2 authority contract. Prior completed erases is
in 0 through `2^53−1`.

## Canonical frame

| Bytes | Field |
|---|---|
| 0–3 | ASCII `FTLR` |
| 4 | Version 1 |
| 5 | Selected successor bank |
| 6 | Displaced lead block ordinal |
| 7 | Page count from the mask length |
| 8–15 | Mixed sequence |
| 16–23 | Successor generation |
| 24–31 | Prior completed erase count |
| 32–47 | Stale mask |
| 48–51 | CRC-32C of bytes 0–47 |

Write multibyte values in little-endian order. Page p uses bit p modulo 8
of byte 32 plus p divided by 8. Set every unused mask bit to zero. A later
slot adapter uses the existing terminal commit marker after the frame.

Encode checks bank, block, page count, sequence, successor generation,
prior wear, and at least one Stale page, in that order. Use
`ErrBank`, `ErrBlock`, `ErrPageCount`, `ErrSequence`,
`ErrSuccessorGeneration`, `ErrPriorWear`, and `ErrNoStalePages`.
Refusals return the all-zero frame.

Decode checks exact length, magic, version, bank, checksum, block,
page count, sequence, successor generation, prior wear, unused bits,
and at least one Stale page, in that order. Use `ErrLength`,
`ErrMagic`, `ErrVersion`, `ErrChecksum`, and `ErrUnusedBits` for
the additional checks. Refusals return the zero record. A successful
record owns its Stale slice. Re-encoding it reproduces the original
52 bytes exactly.

The later binding, publication, and recovery steps establish the
exact selected authority and target at the time of the erase. Those
steps also define mixed-log order, activation, and intent retirement.

## Evidence

Pin independently computed full hex frames for bank 0, block 0 and
width 1, bank 1, block 127 and width 128, and a non-byte-aligned
width. Exercise maximum unsigned sequence and generation. Compute
CRC with an independent bitwise Castagnoli implementation. Compare
every nonempty mask for widths 1 through 8, width boundaries, exact
refusal precedence, detachment, and canonical round trips.

Check the full frame's bit positions, malformed lengths, recomputed
checksum payload errors, unused mask bits, and an empty mask. Keep
named controls for accepting an empty mask and ignoring checksum.
Run both build recipes, offline tidy, race, vet, 100,000 guided raw
frames, Linux/386 execution and Windows AMD64 compilation.
