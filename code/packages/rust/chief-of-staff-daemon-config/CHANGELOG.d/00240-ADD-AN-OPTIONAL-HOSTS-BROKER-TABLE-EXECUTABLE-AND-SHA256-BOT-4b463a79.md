- Add an optional `[hosts.broker]` table: `executable` and `sha256`, both
  required when the table is present (D18S P2.6d-2b). The digest is
  64 lowercase hex digits; anything else is refused.
