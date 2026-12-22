# Changelog

All notable changes to this package will be documented in this file.

## Unreleased

### Added

- Added `RustlsConnector::handshake_over` and `TlsOverStream`, which run the
  handshake and all later I/O over a caller-supplied `Read + Write` transport,
  so a caller can supervise every socket call (for example to enforce a total
  deadline, which per-read timeouts cannot; #22149).
- Added `TlsConnector::connect_addr` so reviewed callers can pin a socket
  address while retaining the canonical server name for SNI and certificate
  verification.
- Made the explicit `connect_addr` server name authoritative over any ambient
  configuration override, with a local TLS regression and IPv6-literal
  selection coverage.
- Normalize bracketed IPv6 URL hosts before Rustls certificate identity and SNI
  selection.
- Added the `TlsConnector` / `TlsStream` trait surface plus a Rustls-backed TLS
  client substrate with WebPKI roots, SNI validation, ALPN policy,
  timeout-aware TCP dialing, peer-certificate access, close-notify support, and
  redacted handshake summaries.
