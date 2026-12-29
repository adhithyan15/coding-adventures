---
category: BUILD files & dependency management
---

# An edge that depends on a hand-written line is missed repo-wide: infer it from what the package builds

**What went wrong.** `lua/board_vm_session` and the AWK package of the same name
build the Rust `board-vm-session` binary in their `BUILD`, but a change to that
crate selected neither (#24265). It was not those two packages: the gap was
repo-wide. The build tool read a package's dependencies only from its own
ecosystem's manifest, so every package that builds Rust from another language
depended on a hand-written `# build-tool: deps=` line. A sweep found 73 such
packages with no direct Rust prerequisite (#24274): Python, Ruby, TypeScript,
Lua, Perl, Elixir, JVM, .NET and Go bindings. The
hand-written lines failed silently too: a name matching no package was
dropped, and an empty one read the next line's words. CI stayed green because
the tests that would have failed never ran.

**The fix.** The build tool now infers the edge from the package's own
`Cargo.toml` paths and its BUILD's cargo commands, and refuses a declared name
that matches nothing. Declare `# build-tool: deps=rust/<crate>` only for what
inference cannot see: cargo run from a script.

The first version of the inference still dropped edges without a word: a `-p`
naming an excluded crate, and a path through `$REPO_ROOT`, matched nothing and
added nothing. Inference that skips what it does not understand has the same
failure as the missing line. It now refuses.

**Do differently.** When a gap is found in one package, search for its shape
across the repository before fixing that one. To check an edge, commit a
throwaway change to the far side, run the build tool with `-diff-base HEAD~1
-emit-plan`, and look for the package in `affected_packages`. A green run is
not evidence; absence from the list is silent.
