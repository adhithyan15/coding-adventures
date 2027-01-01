## Host names are never IP addresses

- **Security (CWE-20, CWE-1286):** `host_name` accepted `127.0.0.1`,
  `169.254.169.254`, `999.999.999.999`, `2130706433`, `010.010.010.010` and
  `0x7f.0.0.1`. The last label must now start with a letter (RFC 1123 §2.1),
  as in `http_url`; the module comment no longer says the RFC states no rule.
- **Breaking:** `BuiltIn` is `#[non_exhaustive]` with private fields, read by
  `name()`, `module()` and `accepts()`.
- README: the measured cost of a `host_name` search, that the 253 limit counts
  text after the name, what `http_url` refuses in a domain, and that MIME
  quoted strings accept the C1 controls.
