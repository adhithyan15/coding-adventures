# Board VM protocol v1 vectors

`frames.tsv` is the canonical first slice of the language-neutral BVM01
conformance corpus. See
[`BVM09`](../../../../specs/BVM09-board-vm-protocol-conformance-corpus.md)
for the stable TSV schema, exact error categories, scope, and follow-up slices.

`reference.py` independently computes CRC-16/CCITT-FALSE, ULEB128, COBS, and
framed bytes with Python's standard library. Run `python3 reference.py --check`
to verify the committed vectors. The script does not import or execute any
Board VM implementation.

`response-exchanges.tsv` is a separate high-level session corpus. It pins the
expected response flag forms and correlation relations without changing the
structural frame vectors: generic codecs continue accepting every defined v1
flag combination, while client sessions admit successful replies only at
`0x02` and ERROR replies only at `0x06`. Rust and TypeScript client tests consume
these rows through their public ping APIs. Rust decodes a valid correlated
ERROR into `BoardError`; this TypeScript slice reports its existing typed
`UnexpectedResponse` and closes because it has no remote ERROR payload API.

## Endpoint PING sessions

`ping-session.tsv` is a separate, closed session-level corpus defined by
[BVM09](../../../../specs/BVM09-board-vm-protocol-conformance-corpus.md). It
records nine Device/Loopback endpoint cases and four host-only response
expectations. Rust endpoint tests consume the nine endpoint rows. The four host
rows specify behavior but are not runtime-qualified by those endpoint tests.
`frames.tsv` and `reference.py` remain unchanged; `reference.py --check`
validates only the frame and payload vectors.
