- `SecretName` restricts names to `[a-z0-9][a-z0-9._-]{0,119}` with no `..`,
  because the name is used verbatim as a storage key. `storage-fs`
  hex-encodes keys into file names, so 120 bytes becomes 240 characters,
  under `NAME_MAX`.
