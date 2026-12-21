- `parse_request` validates the model's arguments:
  - `GET` and `POST` only.
  - A request-header allowlist; CR, LF and NUL are refused in values.
  - Bounded URL, header and body sizes.
  - Duplicate keys refused at every level.
  - A credential is a lease reference, with nowhere for a plaintext secret to
    go.
