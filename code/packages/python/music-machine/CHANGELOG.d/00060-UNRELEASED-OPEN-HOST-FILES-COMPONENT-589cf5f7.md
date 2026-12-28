## [Unreleased] - Open host files component by component

- CWE-367: the host adapter opens each directory relative to the one above it with `O_NOFOLLOW`, so a parent swapped for a symlink after the path check is refused. Windows has no `dir_fd` and keeps the check-then-open gap.
