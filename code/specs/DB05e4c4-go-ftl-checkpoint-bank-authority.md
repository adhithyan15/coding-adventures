# DB05e4c4 — Encode the NAND checkpoint bank authority

A metadata bank stores an FTLC snapshot in guarded NAND fragments.
The authority follows those fragments in the page computed from the
first FTLC header. It records which bank generation published which
snapshot. Later work binds it to the physical bank, resolves torn
markers, and chooses the active bank.
[Checkpoint frame](DB05e4b5-go-ftl-checkpoint-frame.md) · [Bank capacity](DB05e4c1-go-ftl-checkpoint-bank-capacity.md) · [Header width](DB05e4c3-go-ftl-checkpoint-header-width.md)

Add Go package `ftl-checkpoint-bank-authority` with
`Encode(record Record) ([]byte, error)` and
`Decode(frame []byte) (Record, error)`. Expose `FrameSize = 52`.
The record carries `Bank uint8`, `Generation uint64`,
`MixedSequence uint64`, `CheckpointLength uint32` and
`CheckpointChecksum uint32`. The bank is 0 or 1. Generation
starts at 1 and uses its full unsigned width. Mixed sequence 0
denotes a snapshot without a committed mixed record. The length
is between the FTLC codec's minimum (16) and maximum (1220)
inclusive. Checksum 0 is admissible.

All multibyte fields are little-endian.

| Offset | Width | Field |
| --- | --- | --- |
| 0 | 4 | ASCII FTCA |
| 4 | 1 | Version 1 |
| 5 | 1 | Bank |
| 6 | 2 | Reserved zeros |
| 8 | 8 | Bank generation |
| 16 | 8 | Mixed sequence at the snapshot boundary |
| 24 | 4 | Complete FTLC frame length, including its checksum |
| 28 | 4 | The trailing checksum value from that FTLC frame |
| 32 | 16 | Reserved zeros |
| 48 | 4 | CRC32C of bytes 0 through 47 |

The checkpoint checksum identifies the FTLC payload in the fault
model. Use the checksum stored at the end of the frame. CRC32C
over a full FTLC frame including its own checksum yields the same
residue for different valid payloads. A later reader verifies the
full FTLC frame, the actual bank and authority page, and the
snapshot watermark before accepting the record. Bank generation
and mixed sequence advance under separate rules.

Encode checks bank, generation and checkpoint length in that
order. Decode checks exact width, magic, version, bank and all
reserved bytes, then checksum, generation and checkpoint length.
Expose named errors for these refusals. Encode returns nil on
refusal and detached bytes on success. Decode returns the exact
zero record on refusal and the complete value on success.

Provide portable golden bytes for both banks and sequence 0,
large generations and sequences, and length extrema. Verify
them with independent byte placement and checksum arithmetic.
Enumerate single-bit corruption, truncation, extra data, paired
invalid fields and recommitted semantic edits. Use two
independently valid FTLC frames of equal length with different
payloads to demonstrate the checksum field's intended binding.
Run both build lists, race, vet, tidy, 386, guided inputs and a
clean witness for each mutation control. Keep the authority codec
pure so its byte contract can be ported directly.
