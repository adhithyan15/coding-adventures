# Changelog

## Unreleased

- Add the separate HTML 2.0 paragraph and H1 text profile with typed errors and
  original-byte offsets.
- Add the separate text-only HTML 2.0 UL/OL list profile with typed errors,
  original-byte offsets, and unchanged item-byte preservation.
- Add the separate HTML 2.0 text-only document-shell profile with inferred
  HTML, HEAD, and BODY containers and original-byte diagnostics.
- Add the strict HTTP/1.0 request-line parser and encoder for GET, HEAD, and
  POST with the HWEB08 ASCII target subset.
- Add the HTTP/1.0 status-line parser and encoder with byte-preserving reason
  data and the HWEB23 100–599 status range.
- Add the HTTP/1.0 field-line parser with detached, byte-preserving name and
  value strings using the HWEB29 token and RFC TEXT octet rules.

## 0.1.0

- Add the Go HTTP/0.9 codec and archived 1992 HTML Tags tree builder.
- Match the shared historical-web vectors and omission/raw-text recovery rules.
- Pin `GOTOOLCHAIN=local` on each Windows Go command so the setting survives
  the build tool's separate `cmd /C` invocations.
- Add the HTTP/1.0 header-block parser, preserving ordered duplicate fields
  and requiring one terminal empty line with no following bytes.
- Add the HTTP/1.0 response-head parser by composing the status-line and
  header-block profiles with an exact end-of-head boundary.
- Add the bounded HTTP/1.0 Content-Length value parser with SP/HT-only outer
  trimming and a documented signed 64-bit teaching limit.
