- Security (#22131): `open_chief_vault` checks the KEK's directory with
  `check_owner_only_directory` before reading the KEK, and refuses with the
  new `ChiefDaemonError::ChiefVaultKekDirectory`. Whoever could write that
  directory could replace the vault's freshness anchor. **Upgrade note:** the
  directory must now be mode `0700` and owned by the daemon's user even
  without `[hosts.broker]`; run `chmod 700` on it. The pairing vaults' KEK
  directories are not checked by this change.
