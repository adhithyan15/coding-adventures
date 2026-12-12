---
category: Rust
---

# A Windows filesystem path prefix must be combined with its root before metadata checks

On Windows, `Path::components()` yields a drive or UNC `Prefix` separately from
its `RootDir`. A verbatim canonical path such as `\\?\C:\repo` therefore
starts with `\\?\C:`. Calling `symlink_metadata` on that incomplete prefix
returns `ERROR_INVALID_FUNCTION`; it is not a volume root to inspect. This broke
the shared VOS evidence manifest guard on canonicalized paths, including the
paths used by `vos-link` cleanup.

Keep this walk streaming. A vector of every cumulative prefix retains the sum
of all path lengths, so a long path can amplify into very large memory use
before the first metadata check. Reuse one growing `PathBuf`, pass each
complete probe to the checker immediately, and stop at the first absent parent
in read/remove mode.

Build the path with each component, but treat the prefix as syntax and perform
the first metadata check only after the root separator has been appended. Reject
drive-relative paths such as `C:repo\manifest.json` before probing: their
implicit per-drive current directory cannot be skipped safely. Apply the same
prefix-plus-root rule to UNC paths, checking the complete share root and each
following directory. Keep link and reparse-point checks on every probe. When a
test invokes the `cmd` builtin `mklink`, translate only recognized canonical
verbatim drive or UNC spellings for that command; do not change paths used by
the safety checks or treat device namespaces as ordinary paths.
