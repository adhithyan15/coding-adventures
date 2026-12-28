- Windows: the supply walker builds manifest paths with `Path`.

  ### Fixed (tests only; the library is unchanged)

  - The CWE-1104 test failed on Windows with `NotFound`. It cut
    `CARGO_MANIFEST_DIR` at `/`, so a `\` path was one part, and the first `..`
    removed all of it. Directories are now `Path`s.
  - A `path =` with a backslash in its text is a finding and is not followed.
    Cargo reads `\` as a filename character on Unix and as a separator on
    Windows, and the walker does not decode TOML escapes, so a guess could
    walk a different directory from the one Cargo builds.
  - A manifest the walker cannot read was a panic. It is now a finding that
    names the directory, so the test still fails.

  ### Added

  - Controls for CRLF manifests, paths with a backslash or a TOML escape, and a
    missing manifest.
