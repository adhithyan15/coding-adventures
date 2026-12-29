- Canonicalize only test-owned temporary roots before invoking the strict
  no-follow filesystem adapter. Keep caller-supplied paths and provider
  behavior unchanged; verify raw Darwin-style aliases and nested user symlinks
  with Linux controls, then qualify native macOS behavior in hosted CI.

