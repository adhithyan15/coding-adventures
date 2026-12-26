- Add `open_chief_vault`. It returns `None` when `[vault] kek_path` is absent.
  Otherwise it reads the owner-only KEK and unseals the vault storage root,
  initializing it on first use. This is the single way to open the Chief
  vault: `chief-of-staff vault put` uses it now, and startup registration
  (P1.4c) will use it next. Adds `ChiefDaemonError::ChiefVaultSecret` and
  `ChiefVault`.
