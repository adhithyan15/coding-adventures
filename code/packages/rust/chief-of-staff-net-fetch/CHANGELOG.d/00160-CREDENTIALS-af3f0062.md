- Credentials:
  - The secret is injected into exactly one allowlisted header.
  - It must be 8–4096 bytes of printable ASCII.
  - The lease is redeemed only after authorization and the address check.
  - Every echo is masked in place, with each byte becoming `*`, twice: on
    the raw zeroizing response before anything parses or copies it, and on the
    decoded body, where chunk boundaries inside an echo have been joined back
    together. A per-byte matcher accepts each byte as itself, as `%XX` in
    either case, as `\u00XX`, as a backslash escape, or as `+` for a space. It
    never builds an encoded copy of the secret.
  - A truncated credentialed body loses a fixed-length tail that depends only
    on the needles' lengths, so the tail treatment is not an oracle.
  - `CredentialSource::redeem` receives the destination `host:port` (V-S7), so
    the vault can refuse to send a secret to a host it was not provisioned for.
  - Request and response buffers are zeroizing.
