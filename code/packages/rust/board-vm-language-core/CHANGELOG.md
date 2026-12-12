# Changelog

## Unreleased

- Reject `RUN_REPORT` return counts larger than the remaining minimum Value-tag
  bytes before reserving the return vector, and use fallible reservation with
  typed language-core errors.

- **Windows build.** `collect_matching_dir_paths` is only called by the Unix
  serial-device scan, so on Windows it was dead code and `-D warnings` failed the
  crate. It now carries the same `#[cfg(unix)]` gate as its only caller.
