- `rotate_kek` support: re-wraps DEKs under a new master KEK without
  re-encrypting bodies; restartable, crash-safe, and back-compat with
  the retired KEK's password (the retired entry keeps its own salt
  and verifier so both passwords can unseal during and after rotation).
