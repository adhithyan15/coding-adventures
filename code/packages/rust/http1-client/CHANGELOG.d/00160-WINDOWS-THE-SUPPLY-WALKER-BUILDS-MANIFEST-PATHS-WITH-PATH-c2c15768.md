- Windows: the supply walker builds manifest paths with `Path`.

  ### Fixed (tests only; the library is unchanged)

  - Directories are now `Path`s, not strings cut at `/`. This builds on the
    earlier Windows fix, which respelled `CARGO_MANIFEST_DIR` with `/`; that
    respelling and its control are kept.
  - The walker now reads a strict subset of TOML, listed in the module docs.
    What is outside it is a finding or a panic. Before, each of these let
    Cargo build a crate the walker did not look at: quotes or a backslash
    inside a `path`; a TOML escape in a path or a key; `=` inside a quoted
    key; a header with leading or trailing space; `target` written as one
    value; a quoted key such as `"'path'"`; and a `path` under
    `build_dependencies` covering for `build-dependencies`.
  - A `path` beside `workspace = true` was followed, though Cargo ignores it
    and takes the workspace root's definition. It is now reported.
  - `patch` and `replace` tables were skipped, though either can redirect a
    `path` that is followed. They are now reported.
  - A manifest the walker cannot read was a panic. It is now a finding that
    names the directory, so the test still fails.

  ### Added

  - Controls for CRLF manifests, a missing manifest, and each refusal above.
