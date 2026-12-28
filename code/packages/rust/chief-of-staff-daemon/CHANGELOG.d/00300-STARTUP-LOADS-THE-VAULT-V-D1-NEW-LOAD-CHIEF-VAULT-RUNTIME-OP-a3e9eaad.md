- **Startup loads the vault (V-D1).** New `load_chief_vault_runtime` opens the
  vault and registers every sealed record, all or nothing. A corrupt record
  stops startup with the new `ChiefDaemonError::ChiefVaultLoad`. `run` loads
  it before anything serves. `compose_host_data_plane` loads the keyring and
  the vault the same way.
