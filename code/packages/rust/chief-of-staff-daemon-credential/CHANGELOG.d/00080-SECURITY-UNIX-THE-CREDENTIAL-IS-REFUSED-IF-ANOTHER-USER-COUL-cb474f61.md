- **Security (Unix):** the credential is refused if another user could change its
  directory. Every directory from `/` to the credential must be owned by the
  effective user or root and not writable by group or others (a sticky directory
  above the credential's own, such as `/tmp`, excepted), using the secret-file
  crate's `open_protected_parent` walk. The new error is
  `CredentialFileError::UnsafeParentDirectory`. An existing install with a
  group-writable directory is now refused until `chmod go-w` is run (#22580).
