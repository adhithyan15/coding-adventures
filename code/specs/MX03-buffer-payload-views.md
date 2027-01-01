# MX03 — Borrowed buffer transfer payloads

[MX03](MX03-executor-protocol.md) provides typed buffer upload requests and
buffer data responses. When an application already owns the encoded
message bytes, it may inspect and borrow these data without another
allocation or copy. The Rust views accept the decoded frame kind, the
payload for exactly that frame, and an inclusive data byte cap.

`UploadBufferView::from_payload(kind, payload, max_data_len)` accepts an
MX03 `Request` whose existing payload tag is 0x03. It returns the
`BufferId`, the unsigned 64-bit byte offset, and a data slice borrowed
from the encoded payload. `BufferDataView::from_payload` accepts a
`Response` whose tag is 0x05. It returns the `BufferId` and borrowed
data slice. Multi-byte fixed numbers are little endian. The existing data
length field is an unsigned 64-bit varint. The length may use a
representable non-minimal encoding. A length with more than 64 payload
bits, or a continuation in the tenth byte, is refused. This leaves the
existing owned decoders and wire bytes unchanged.

Validation proceeds in this order. The supplied frame kind must match
the view (`BufferViewError::WrongKind`). The tag, fixed fields and
length must decode (`BufferViewError::Wire`). The declared data
extent including the prefix must fit a Rust byte slice
(`DataLengthOverflow { prefix_len, data_len }`). The data length must
then meet the caller's cap (`DataLimitExceeded { data_len, max_data_len }`).
An upload's destination end, `offset + data_len`, must fit `u64`
(`UploadOffsetOverflow { offset, data_len }`). Finally, the payload must
contain all the declared data and no trailing bytes. Short fields or data
and trailing bytes retain their existing `WireError` variants, wrapped
in `BufferViewError::Wire`. An exact cap or extent bound is inclusive.

The data can be empty, and a zero-byte upload at offset `u64::MAX` is
valid as wire metadata. A borrowed view does not check a buffer's
existence, allocated extent, shape or dtype. It performs no I/O and
retains no state. The caller owns transport framing, buffer admission and
execution. No frame prefix helper is required to use the views.
