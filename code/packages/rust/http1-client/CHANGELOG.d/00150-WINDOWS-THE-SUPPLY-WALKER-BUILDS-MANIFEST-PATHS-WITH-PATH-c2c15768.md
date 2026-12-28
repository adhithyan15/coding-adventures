- Windows: the supply walker builds manifest paths with `Path`.

  ### Fixed (tests only; the library is unchanged)

  - The CWE-1104 test failed on Windows with `NotFound`. It cut
    `CARGO_MANIFEST_DIR` at `/`, so a `\` path was one part, and the first `..`
    removed all of it. Directories are now `Path`s, and a `\` in a manifest's
    `path =` separates like `/`.
  - A manifest the walker cannot read was a panic. It is now a finding that
    names the directory, so the test still fails.

  ### Added

  - Controls for CRLF manifests, `\` separators and a missing manifest.
