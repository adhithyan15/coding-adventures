- **New crate**: the D18U sealed secret record. It is the format that lets a
  Chief of Staff vault secret, and the VLT06 admission policy it carries, live
  on disk in `vault-sealed-store`. Before this crate nothing serialized between
  `ChiefVaultRuntime` and the sealed store, so the vault could be populated only
  by test code. That gap blocked backlog item P1.4 (#13980).
