### Restored package-local Windows Python test selection

- Windows package builds now use package-local test commands and skip only
  filesystem-positive scalar-affine checks that require the documented POSIX
  pinned-directory adapter. Pure tests and the Windows refusal oracle remain
  active.
