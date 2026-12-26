- Add `vault put`, `vault delete` and `vault list` (D18U, P1.4b on #13980).
  These are local commands that open the Chief vault through the daemon
  crate's `open_chief_vault`, and never contact the daemon:
  - `put` reads the secret from stdin through a bounded, single-allocation
    zeroizing read, and refuses an interactive terminal before reading
    anything.
  - The vault is opened before stdin is read, so a configuration or KEK
    problem means the secret is never read into memory.
  - Output never contains a value.
