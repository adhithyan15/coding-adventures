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

## First source-bound VER adopter

`code/specs/board-vm-protocol.warrant` currently binds only the public
`crc16_ccitt_false(&[u8]) -> u16` export. Its generated native evidence runs a
pinned independent Python `binascii.crc_hqx` table for all 256 singleton bytes,
the empty input, and the published `123456789 -> 0x29B1` check vector. A separate
model-only lemma checks two bit-step expressions across all 65,536 `U16` states;
it does not call or establish the Rust implementation.

The evidence scope is one-byte inputs plus those two named messages. CRCs for
arbitrary-length inputs, other protocol exports, other Board VM layers, and
other language lanes remain open. The build derives the harness and fixture,
runs the actual source-bound test and its negative controls, and exercises a
source mutation in an isolated temporary copy. This slice does not create a
package assurance report or verification/release tier.

The fresh-manifest controller resolves its temporary parent before invoking
the Rust writer. This preserves the writer's symlink checks while supporting
system temp paths whose macOS spelling contains `/var/folders` aliases.
