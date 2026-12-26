---
category: Rust
---

# A permission bit is not a publication signal; link a finished file into place

The Chief daemon credential was created at its final name with mode `000` and
made readable with `fchmod` once written, so that other creators would treat
`EACCES` as "still publishing". Two things broke it (see #22133 and #22554). A
creator that failed or crashed left the `000` file at the final name for ever,
and root (`CAP_DAC_OVERRIDE`) opens a `000` file, so it saw the half-made one.

The fix is to publish by name: write and `fsync` a private temporary file in the
same directory, then `linkat` it to the final name, which fails rather than
replaces when the name is taken. Remove the temporary name in a `Drop` guard so
every error path is covered, and run the race test both as root and as an
unprivileged user, because each hides failures the other shows.
