- **HIGH**: a CR, LF or space in the URL went verbatim onto the request line,
  defeating the header allowlist. Fixed at the root in `operation-primitives`'
  preflight (RFC 3986 characters only), so every caller is covered.
