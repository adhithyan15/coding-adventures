## 0.1.0

### Added

- PRV00 on the wire: fragments and bounded reassembly, the canonical field
  encoding, handshake messages, the sealed envelope, requests (with
  `SetCredentials` padded to 192 bytes), `Error`, the bodies of `Ok`, `Info`
  and `Status`, and the error names (the wire registry follows). `no_std`, no heap. Issue #23383.
