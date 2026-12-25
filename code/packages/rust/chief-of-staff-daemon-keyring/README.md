# chief-of-staff-daemon-keyring

`chief-of-staff-daemon-keyring` turns the D18 daemon's validated trusted-key
configuration into the `PackageKeyring` used by signed-package verification.
Each configured `.pub` file contains exactly 32 raw Ed25519 public-key bytes.
Keys must use a canonical non-identity point in the prime-order subgroup.
Production keys receive the existing Tier 3 ceiling; developer keys remain
capped at Tier 1.

The adapter resolves `~/` only against an explicit home directory. It rejects
missing paths, final-component symlinks, directories, devices, files of any
other length, and path replacement detected between inspection and the opened
file handle. On Unix, each key file and every directory above it must also be
owned by the effective user or root and not writable by group or other (a sticky
ancestor such as `/tmp` excepted), and no directory on the path may be a
symlink; 0644 files in 0755 directories are fine. Windows ACLs are not yet
inspected. Error messages expose neither configured paths nor key bytes. It
never reads the process environment or writes key material.

## Validation

```sh
cargo test -p chief-of-staff-daemon-keyring -- --nocapture
cargo clippy -p chief-of-staff-daemon-keyring --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc -p chief-of-staff-daemon-keyring --no-deps
```
