# Rust upload identity oracle

This specification binds the Rust client regression tests to the
BVM01/BVM04e host-operation response table. A valid response envelope is not
sufficient: PROGRAM_BEGIN must echo the request's program ID, BVM module
format, total length, and CRC32 declaration; PROGRAM_CHUNK must echo program ID,
offset, length, and exact bytes.

The production client must compare the decoded BEGIN before transmitting the
first chunk. It must compare the decoded CHUNK before transmitting PROGRAM_END.
Use the existing same-tag `ClientError::UnexpectedMessage` for a supported
identity mismatch; do not add a public error variant. Structural decode errors
remain their existing protocol errors, including format byte `0x02` as
`Protocol(UnsupportedValue(2))`.

## Fixed positive vector

Use program ID `0x1234` and the existing 36-byte BLINK module:

```text
42 56 4d 31 01 01 04 00 1a 12 0d 12 01 40 01 20
11 40 02 13 fa 00 40 10 20 10 40 02 13 fa 00 40
10 30 ec 00
```

The independently fixed CRC32 is `0xBAD6949E`. The BEGIN acknowledgement
payload is exactly `34 12 01 24 00 00 00 9E 94 D6 BA`. The CHUNK
acknowledgement payload is `34 12 00 00 00 00 24` followed by the 36 literal
bytes above. PROGRAM_END is `34 12`. A successful upload returns
`UploadReport { program_id: 0x1234, total_len: 36, program_crc32: 0xBAD6949E }`
and sends exactly HELLO, CAPS_QUERY, PROGRAM_BEGIN, PROGRAM_CHUNK,
PROGRAM_END with request IDs 1 through 5.

## Refusal vectors and observable boundary

Each response mutation is applied only after the loopback board successfully
produces the original valid response. Re-encode the modified payload in a
response frame preserving response flags, response type, and outer request ID,
so the test reaches identity validation rather than a transport or frame-CRC
failure.

- BEGIN program ID `0x1235`, length `37`, and CRC32
  `0xBAD6949F` each return same-tag UnexpectedMessage and send no CHUNK.
- BEGIN format byte `0x02` remains Protocol(UnsupportedValue(2)) and sends no
  CHUNK.
- CHUNK program ID `0x1235`, offset `1`, length `37` with one appended byte,
  and a same-length one-byte mutation each return same-tag UnexpectedMessage
  and send no PROGRAM_END.
- The request traces at refusal are exactly [HELLO, CAPS_QUERY, PROGRAM_BEGIN]
  for BEGIN cases and add exactly one PROGRAM_CHUNK for CHUNK cases.

Keep the identity dimensions separate in named tests so five future
single-clause compiled controls have one direct failure each: BEGIN ID, BEGIN
length, BEGIN CRC, exact CHUNK bytes, and PROGRAM_END ID. The byte-content test flips each of
the 288 bit positions of the fixed 36-byte module in turn while preserving
length and all response envelope fields. Length boundary checks cover 0, 1,
35, 36, 37, and u32::MAX plus 32 one-bit mismatches around the fixed length.
Do not count arbitrary nonzero bytes as a pass and do not pool these cases with
the existing RESET oracles.

These checks concern the selected Rust client implementation and do not claim
full-workspace, provider, Go, hardware, release-tier, or universal CVE
qualification.

## Isolated existing board CRC guard vector

The older loopback-client oracle deliberately submits one PROGRAM_CHUNK whose
module byte 10 is flipped while PROGRAM_BEGIN retains the original literal
CRC. The board receives and acknowledges that changed chunk, so its ACK payload
contains those changed bytes. The adapter records the board ACK in
`board_responses`, then relays a separately re-encoded original CHUNK ACK to the
client while preserving the board ACK's response flags, message type, and
request ID; it records that relayed payload in `responses`. After
`upload_program` returns the board's PROGRAM_END CRC error, the top-level
`crc_guard_rejects_changed_chunk_at_program_end` test asserts both recorded
payloads, the exact corrupted outgoing request, unchanged BEGIN CRC, and the
board's exact error `0x0200`. This relay is a fixture stimulus only; the new upload identity oracle independently verifies
that an unmodified client refuses the changed same-length CHUNK ACK before
PROGRAM_END. The active CRC refusal is `LoopbackBoard::handle_program_end` in
`code/packages/rust/board-vm-loopback/src/lib.rs:421`; the similarly named
board-vm-device guard is not this control target. The adapted test uses a separate baseline, so the old CRC guard qualification
does not transfer to it.


## PROGRAM_END identity refusal vector

After valid literal BEGIN and CHUNK acknowledgements, the adapter injects a
coherent PROGRAM_END response with the same response envelope (`flags 0x02`,
message type `0x07`, outer request ID `5`) and only the echoed program ID
changed from the board's literal `34 12` (`0x1234`) to `35 12` (`0x1235`).
During the exchange, the adapter records the actual board reply payload `34 12`
and the injected response payload `35 12` as separate observations. With no
transport or frame corruption, `upload_program` returns the existing same-tag
`ClientError::UnexpectedMessage { expected: PROGRAM_END, actual: PROGRAM_END }`.
After that return, the top-level `end_echo_rejects_wrong_program_id` test checks
both recorded payloads and the transcript: exactly HELLO #1, CAPS_QUERY #2,
PROGRAM_BEGIN #3, PROGRAM_CHUNK #4, and PROGRAM_END #5, with no later request.
The independent literal IDs are fixed rather than derived from production
helpers.
