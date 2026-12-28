---
category: Rust
---

# Resolve task toolchain paths and policy script names before invoking checks

This task's Rust toolchain was installed outside the shell's default PATH. A
formatting invocation without the task environment failed before checking code,
and guessing a policy script name also failed. Resolve installed tool paths and
tracked script names first, then use the same explicit environment for every
check. Scope formatting to the changed package: `cargo fmt --all --check` scans
unrelated workspace packages and can produce a large stream of existing diffs.
Use the exact path returned by a generator too: the lessons helper truncates
long filename slugs, so deriving its filename again can miss the file it created.
For direct-rustc test instrumentation, an explicit `--check-cfg` list should also
declare `test`, `docsrs` and the used feature values. Omitting these declarations
produced diagnostic noise even though the requested test/trace configuration
compiled and passed. Retain the actual commands and warnings with that artifact;
do not relabel it as a warning-free build or silently rewrite its provenance.
Validate retained evidence manifests against tracked files, not only files on
disk. A generic `coverage/` ignore omitted a copied diagnostic directory when
its parent was staged. Renaming that inert directory and checking every manifest
member against the index corrected retention without overriding the ignore.
