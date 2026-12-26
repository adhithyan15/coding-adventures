- `ChiefDaemonError` now reports a `source()` for `Config`, `ChiefVaultSecret`
  and `ChiefVault`. Operators can then see which config field is wrong or why
  the vault would not unseal, rather than only "configuration unavailable".
