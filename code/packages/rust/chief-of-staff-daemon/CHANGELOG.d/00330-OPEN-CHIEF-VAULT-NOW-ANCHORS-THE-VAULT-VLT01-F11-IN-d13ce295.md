- `open_chief_vault` now anchors the vault (VLT01 F11) in
  `<kek_path>.freshness/`, created owner-only next to the KEK. A consistent
  snapshot of the storage directory put back, records and index together, is
  `Tamper` at startup. The index alone could not catch that. A new
  `ChiefDaemonError::ChiefVaultAnchor` reports an anchor directory that
  cannot be opened, or one that is writable by others.
