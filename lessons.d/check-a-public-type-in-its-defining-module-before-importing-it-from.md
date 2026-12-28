---
category: Rust
---

# Check a public type in its defining module before importing it from a crate root

The first Pomsky CPU bridge imported `safex_vm::Node`, but that public struct
is exposed through `safex_vm::ir::Node`, without a crate-root re-export. The
compiler rejected the assumption with E0432 before tests ran.

Inspect the defining module and the crate's actual `pub use` list before adding
a cross-crate import. Use its existing public path rather than widening another
package's exports. After formatting, reread the current lines before applying
a patch, and use the exact lesson path returned by the helper (long titles have
truncated filenames). Rerun the failed compile/test command after the fix.

The same consumer test initially assumed the VM's `with_limits` test helper was
public. It is available only inside the VM test crate, so cross-crate tests failed
with E0599. Check visibility and `cfg` as well as method names; exercise the public
constructor with the desired limits instead of reaching into private test APIs.
