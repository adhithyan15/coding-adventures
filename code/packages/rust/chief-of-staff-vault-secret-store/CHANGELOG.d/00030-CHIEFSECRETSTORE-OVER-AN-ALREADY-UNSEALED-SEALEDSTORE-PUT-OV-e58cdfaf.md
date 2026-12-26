- `ChiefSecretStore` over an already-unsealed `SealedStore`: `put` (overwrite is
  rotation), `delete`, `names`, `load_all` (all-or-nothing, bounded at 1024
  records) and `register_all`. `register_all` decodes everything before it
  registers anything, so a corrupt record leaves the runtime untouched.
