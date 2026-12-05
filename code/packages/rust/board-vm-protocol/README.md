# board-vm-protocol

`no_std` frame and payload codecs for the Board VM binary protocol.

The crate owns the byte-exact pieces shared by firmware runtimes and host SDKs:
ULEB128, CRC-16/CCITT-FALSE, COBS stream framing, raw frame parsing, and compact
payload encoders for the first interactive hardware flows.

Golden vectors such as `GOLDEN_HELLO_PAYLOAD_BVM_V1`,
`GOLDEN_HELLO_RAW_FRAME_BVM_V1`, and `GOLDEN_HELLO_WIRE_FRAME_BVM_V1` are kept in
the crate so non-Rust SDKs can assert byte-for-byte compatibility without
depending on the Rust implementation.

The first shared conformance corpus lives outside this Rust package at
`code/fixtures/board-vm/protocol/v1/frames.tsv`. Its stable TSV schema includes
wire bytes and typed accepted/error outcomes for CRC, frame decoding, HELLO,
HELLO_ACK, capability and report headers, upload/run/store/error payloads,
PING/PONG, and all tagged `Value` forms. `reference.py` independently calculates
CRC-16/CCITT-FALSE, ULEB128, COBS, and payload bytes using only Python's standard
library; the package `BUILD` checks that reference before running the Rust
consumer tests. COBS decoding rejects literal zero bytes inside a code/data span; the terminal
wire delimiter is the only literal zero byte in encoded wire bytes. New language SDKs should read the same fixture rather than
derive expected bytes from this crate.

The slice tests every truncation point of valid HELLO/PING wire and raw frames,
frame payload ULEB width boundaries, and deterministic valid/error boundaries
for the payload decoders. It does not cover array-bearing report bodies, BVM02
bytecode, fuzzing, or proof tiers; those are separate corpus slices.
