---
category: Rust
---

# A command run from a package directory cannot use repository-root-relative manifest paths

A strict Rust verification command changed its working directory to the new
package but kept `--manifest-path code/packages/rust/...`, which is meaningful
only from the repository root. Cargo failed before running any check. Decide
the working directory first: from a package directory use `Cargo.toml` for the
package or `../Cargo.toml` for the owning workspace; from the repository root
use the full repository-relative path. Keep every path in a compound command
consistent with that one working directory.

The inverse also fails in this monorepo: the repository root has no
`Cargo.toml`. After a repository-relative source edit, use
`cargo fmt --manifest-path code/packages/rust/Cargo.toml -p <package>` or switch
to the Rust workspace for the Cargo step. A source-edit command and a formatter
need their own path checks. Stop on a failed edit/format command (`set -e` for
shell orchestration), and verify that a filtered test invocation executed the
intended test rather than accepting a zero-test exit status.

Also await the source-copy command's actual completion before starting a
native rebuild. An executor response with a running session is not completion;
starting Cargo then can produce a successful stale build. Check source and
binary hashes before timing, and exclude any stale artifact from evidence.
