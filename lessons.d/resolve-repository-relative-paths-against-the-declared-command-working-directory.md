---
category: Repo policy / workflow reminders
---

# Resolve repository-relative paths against the declared command working directory

A changelog writer used a repository-relative path while the command's working
directory was already the package directory. The write failed; later build
commands still ran because the shell did not stop on that failure. The shard
was subsequently created from the repository root and verified before commit.

Choose one path base for a command: repository-relative paths from the root,
package-relative paths from the package, or explicit absolute paths. Check file
creation separately before starting dependent validation, and use fail-fast
shell execution when a later step depends on an earlier one succeeding.

For repository helper commands, inspect the documented argument vocabulary
instead of guessing it. For example, lessons use the full category
`Repo policy / workflow reminders`; the shorthand `workflow` is rejected.

The repository root is not the Rust workspace root. When a batch writes docs
from the root and then invokes Cargo, either change its declared working
directory to `code/packages/rust` or pass that workspace's `Cargo.toml` through
`--manifest-path`. Keep fail-fast execution so a failed formatter cannot be
mistaken for successful validation of later steps.
