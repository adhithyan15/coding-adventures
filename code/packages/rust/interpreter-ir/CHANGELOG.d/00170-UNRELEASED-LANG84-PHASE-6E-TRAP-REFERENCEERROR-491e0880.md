## Unreleased (LANG84 phase 6e — `Trap.ReferenceError`)

- **`exception_kind::TRAP_REFERENCE_ERROR`** (`"Trap.ReferenceError"`) joins
  `ALL_TRAP_KINDS` (now seven) with the stable id 7: reading a name that is
  not bound yet (JavaScript's temporal dead zone) or at all. It is the kind
  `javascript-iir-compiler` emits in place of its two VM-only ReferenceError
  builtins. Ids 1–6 are unchanged; the pinned-id test gains the new row and
  `trap_kind_name(8)` is now the first unused id.

