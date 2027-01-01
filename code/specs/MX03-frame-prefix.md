# MX03 — Bounded frame prefix admission

[MX03](MX03-executor-protocol.md) defines the V1 frame layout. A
caller receiving that format incrementally can inspect its header before
reading or allocating the payload. This opt-in Rust API takes a borrowed
byte slice and an inclusive payload byte cap. It reads only the header, at
most 20 bytes, and performs no allocation or I/O.

`MessageFrame::inspect_prefix(bytes, max_payload_len)` returns
`Result<Option<FramePrefix>, FramePrefixError>`. The cap is a `u64`
and applies only to the payload. A complete header returns `Ok(Some(prefix))`
even if the payload is absent, partly present or followed by another
frame. The result contains the ordinary `MessageKind`, the opaque
little-endian `u64` correlation ID, and the header, payload and full frame
lengths in `usize`. The caller can compare the available byte count with
`frame_len`, take the first frame when it is available, and use the rest as
the next prefix. A zero-byte payload is valid with a zero cap.

An empty slice or syntactically valid incomplete header returns
`Ok(None)`. A version or kind refusal is reported as soon as its byte is
available, using the legacy field errors in `FramePrefixError::InvalidHeader`.
A complete V1 header contains ten fixed bytes followed by one to ten
base-128 length bytes. Representable non-minimal encodings keep their
actual header length. The tenth length byte must be 0 or 1. Any other
value returns `PayloadLengthOverflow` immediately. The cap is applied
only after the length terminates.

After a complete valid length, the decoder checks the full extent first.
If the payload cannot convert to `usize`, adding the header overflows, or
the result exceeds the maximum extent of a Rust byte slice
(`isize::MAX`), it returns `FrameLengthOverflow { header_len, payload_len }`.
Otherwise an extent whose payload exceeds the caller's cap returns
`PayloadLimitExceeded { payload_len, max_payload_len }`. A bound
equal to the payload length admits the header. The selected order is
fixed header syntax, length syntax, frame extent and payload policy.

This API leaves end-of-stream, body collection and message decoding to
its caller. It assigns no meaning to the correlation ID beyond the
existing wire layout and does not inspect or decode payload bytes.
`MessageFrame::from_bytes` retains its existing interpretation of the
full owned frame and its trailing-byte behavior. No wire fields change.
