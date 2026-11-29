# coding-adventures-tls13-hkdf-label

Small RFC 9846 §7.1 framing package for the TLS 1.3 HkdfLabel structure. It
serializes the output length, tls13-prefixed opaque label, and context. It fits
below HKDF and key-schedule packages in the TLS stack: this package frames
bytes only and performs no key derivation.

```python
from coding_adventures_tls13_hkdf_label import HkdfLabel

label = HkdfLabel.create(32, b"key", b"\x01\x02")
buffer = bytearray(label.encoded_len)
label.encode_into(memoryview(buffer))
assert buffer.hex() == "002009746c733133206b6579020102"
```

The caller label is 1..249 bytes, context is 0..255 bytes, and output length
accepts the full unsigned 16-bit range. encode_into requires a writable,
contiguous one-dimensional memoryview with format B; its tail remains
unchanged. See `code/specs/tls13-hkdf-label-python.md` for exact errors,
validation order, and evidence limits. The tests load the single canonical
corpus from the Rust package and invoke this public API separately from the
independent standard-library oracle replay.
