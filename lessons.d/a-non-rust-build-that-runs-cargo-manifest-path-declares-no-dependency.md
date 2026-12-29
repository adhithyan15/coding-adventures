---
category: BUILD files & dependency management
---

# A non-Rust BUILD that runs cargo --manifest-path declares no dependency edge; add # build-tool: deps=rust/<crate>

**What went wrong.** `lua/board_vm_session` and the AWK package of the same name
build the Rust `board-vm-session` binary in their `BUILD` and drive it in their
tests, but a change to that crate selected neither (#24265). The build tool
reads a package's dependencies from its own ecosystem's manifest (Lua: the
rockspec; AWK: nothing, it is not a known language). It reads `cargo
--manifest-path` lines only for the BUILD-front rule, never as edges. CI stayed
green because the tests that would have failed never ran.

**The fix.** `# build-tool: deps=rust/board-vm-session` in each `BUILD`. It is
read for every language, `unknown` included, and the crate's own Cargo edges
carry the rest of the closure. Name it in the platform BUILD files that run
cargo.

**Do differently.** A `BUILD` that reaches outside its own ecosystem declares
that edge. Prove it: commit a throwaway change to the far side, run the build
tool with `-diff-base HEAD~1 -emit-plan`, and look for the package in
`affected_packages`, before and after. A green run is not evidence; absence
from the list is silent.
