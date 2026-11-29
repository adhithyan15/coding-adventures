# ftl-checkpoint-bank-authority (Go)

This pure package encodes and decodes the portable 52-byte FTCA bank authority
record. It preserves the exact bank generation, mixed-sequence boundary, FTLC
frame width, and FTLC trailing checksum in a canonical little-endian frame with
Castagnoli CRC32C protection. It does not inspect NAND or choose an active bank.

`testdata/golden.json` contains portable vectors for both banks, sequence zero,
full-width generations and sequences, and the minimum and maximum FTLC widths.
