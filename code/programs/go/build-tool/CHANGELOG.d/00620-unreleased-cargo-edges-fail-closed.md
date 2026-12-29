## Unreleased: cargo edges fail closed

- A crate that is no package (the JNI bridges) passes its path dependencies to
  the packages that build it and is an input of theirs, for selection and for
  the cache hash. A change to `rust/conduit-jni` affected nothing.
- `$REPO_ROOT` and `$(git rev-parse --show-toplevel)` are read as the
  repository root.
- A cargo command whose crate cannot be told stops the run.
- Cargo edges are read from every platform's BUILD front.
- A package hashed whole refuses a symbolic link.
- A shard installs the same toolchain for a language as the whole plan does
  (`awk` and `mosaic` asked for Rust only in the latter).
