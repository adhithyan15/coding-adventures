- **`--profile-kind` pins the profile kind** (security review finding).  `--check` and `--generate` accept
  `--profile-kind transform|decompressor` and refuse a profile file with another kind
  (`AuditProfile::verify_pin`); lzw's BUILD lines pin `decompressor`, arithmetic's `transform`.
  Spec notes that profile files are read through symlinks, bound by `profile_sha256`.
