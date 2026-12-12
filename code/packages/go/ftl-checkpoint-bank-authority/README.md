# ftl-checkpoint-bank-authority (Go)

This pure package encodes and decodes the portable 52-byte FTCA bank authority
record in version one and version two. The successor codec retains the current
bank authority and binds the opposite predecessor bank's generation and leading
block erase count. Both formats preserve the FTLC length and trailing checksum
with canonical little-endian fields and Castagnoli CRC32C protection. The
package does not inspect NAND or choose an active bank.

`testdata/golden.json` contains portable vectors for both banks, sequence zero,
full-width generations and sequences, and the minimum and maximum FTLC widths.
`testdata/successor_golden.json` contains independent version-two vectors for
both banks, adjacent generation extremes and the portable predecessor erase
count boundary.
