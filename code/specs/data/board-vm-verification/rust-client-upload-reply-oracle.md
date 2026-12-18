# Literal client upload reply validation scope

## Authority and boundary

This additive test specification follows BVM01 v1, pinned to blob `f766655a71fb6c56304be11355bb1b2f112281dd`, lines 558–581, and the additive BVM04e upload reply requirements. For this change, the new cases cover only the four payload-field checks that already exist in `BoardVmClient::upload_program`: PROGRAM_CHUNK program id, offset, and byte length; and PROGRAM_END program id. This is a subset of upload reply validation, not a claim of complete upload qualification.

The separate BVM04e requirements to echo PROGRAM_BEGIN id/format/length/CRC and compare exact PROGRAM_CHUNK bytes are not asserted here. The current implementation does not perform those comparisons; they are open correctness gaps for separate work, not existing guards claimed as covered. Do not make acceptance claims for altered BEGIN echoes or same-length changed CHUNK bytes. Do not expand this change to BEGIN semantics.

## Literal positive exchange

Use a fresh client and program id `0x1234` for each case, deliberately distinct from outer request ids. Send a valid literal 36-byte blink module with independent CRC-32 `0xBAD6949E`. The normal reply sequence has response flags, unchanged message types, and correlated outer request ids `1`, `2`, and `3` for PROGRAM_BEGIN, PROGRAM_CHUNK, and PROGRAM_END. Payloads are literal little-endian fields and bytes: BEGIN echoes id `0x1234`, format `0x01`, length `36`, CRC `0xBAD6949E`; CHUNK echoes id `0x1234`, offset `0`, and the exact 36 bytes; END echoes id `0x1234`. The positive result is `UploadReport { program_id: 0x1234, total_len: 36, program_crc32: 0xBAD6949E }` and exactly three request/reply exchanges.

Construct valid outer frames with the normal frame checksum while keeping every payload expectation independently literal. Do not derive expected reply payloads by calling a client decoder or by copying values from the decoded request. Assert the request ids, response flags, response message types, and literal payload values independently.

## Isolated malformed acknowledgements

Every case gets a fresh client/transport. Keep the valid BEGIN reply first. Cases:

- CHUNK wrong program id: use a distinct id, keeping offset and the 36-byte payload valid.
- CHUNK wrong offset: use a nonzero offset, keeping id and payload valid.
- CHUNK wrong byte length: encode a coherent length and byte array shorter than the requested 36 bytes; keep id and offset valid and the outer frame well-formed.
- END wrong program id: keep the reply frame and message type valid, but use a distinct payload id.

For each refusal, require `ClientError::UnexpectedMessage` with `expected` and `actual` both equal to that reply's message type. These are payload identity/shape refusals, not unexpected outer message types. On a CHUNK refusal, exactly two exchanges occur; supply a valid queued END reply so a guard-removed mutant can proceed, then assert the intended error before asserting the transcript. On END refusal, exactly three exchanges occur. Never send a later request after the production guard returns.

## Negative-control recipes (future isolated runtime grant only)

Prepare one single-site guard-removal control for each existing check: CHUNK id, CHUNK offset, CHUNK length, and END id. Each control must have a valid positive baseline, change exactly one condition, receive a well-formed reply sequence, and fail only at its named `UnexpectedMessage` assertion when that one guard is removed. No mutant source edits or execution are part of this source-preparation work.

## Explicit limits

No BEGIN echo or exact-byte comparison claim is made here. No source behavior is broadened, and no full-workspace, device, transport, provider, release, or hardware qualification is implied. The original seven-test oracle remains unchanged.
