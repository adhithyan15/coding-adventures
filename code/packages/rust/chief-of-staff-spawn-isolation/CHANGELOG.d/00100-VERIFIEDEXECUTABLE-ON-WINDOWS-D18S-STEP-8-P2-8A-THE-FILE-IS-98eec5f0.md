- `VerifiedExecutable` on Windows (D18S step 8, P2.8a). The file is opened
  sharing read only, so while it is held no one can write, rename or
  delete it. A reparse point at the last component is opened as itself
  and refused. The digest is checked through the handle, as on Unix. Its
  owner must be this user, Administrators, SYSTEM or TrustedInstaller, and
  no other principal may hold a write-class right on it: the share mode
  keeps out new handles, not a writable mapping made earlier.
  `tests/verified_exec_windows.rs` covers the digest and path refusals and
  the held file's immutability, and a file Everyone may write refused.
