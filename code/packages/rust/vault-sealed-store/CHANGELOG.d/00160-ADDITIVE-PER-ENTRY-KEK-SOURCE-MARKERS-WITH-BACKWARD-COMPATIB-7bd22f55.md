- Additive per-entry KEK source markers with backward-compatible parsing:
  source-less v1 manifests remain password-derived, while injected entries
  omit Argon2 salt and cannot be opened through the password path.
