## Unreleased - validator file reads are bounded and contained (#24152)

- The remaining `-validate-build-files` scans no longer read with
  `os.ReadFile`: the metadata-execution scan, the BUILD-front script scan, the
  manifest parsers and the `ci.yml` check now read through
  `internal/buildfile` too: 1 MiB, 16 MiB for `.rs`, 4 MiB for `ci.yml`. No
  truncation. The BUILD lint checks are confined to the repository rather than
  the package directory.
- A refused file (a link out of the repository, a device or FIFO, a symlink
  loop, an oversized or unreadable file) is now a validation failure that names
  it. Before, the scans skipped it, followed it, or saw no lines. A file
  deleted from the working tree is still skipped.
- A BUILD file linked to a sibling package is linted like any other.
- The scans take a `validator.RepoFiles` (`ValidateNoExecutedMetadata` and
  `ValidateBuildFrontInvocations` gained the parameter); `main` supplies
  `DiskFiles(repoRoot)`.
- With discovery on the same reader (#24128), a committed
  `BUILD -> /dev/zero` now stops the run at once, naming the file.
