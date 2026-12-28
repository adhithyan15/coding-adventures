---
category: Rust
---

# A nested Rust test module can inherit a macro without importing it

**What went wrong.** A native regression's child test module explicitly imported
its parent's `macro_rules!` macro even though lexical macro scope already made
it available. The regression compiled and failed as intended, but emitted an
unused-import warning that would fail the required warnings-denied check.

**What worked.** Preserve the real semantic-red result and remove only the unused
import. Confirm the warning-free regression still fails before changing the
production implementation, then keep that exact test source through the fix and
mutation/restoration checks.

**Do differently.** Distinguish lexical macro scope from imports used by sibling
modules. A test reaching its intended assertion does not mean its build is
warning-free. Do not silence the warning globally or treat the diagnostic
cleanup as a production fix.
