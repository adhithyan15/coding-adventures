## Unreleased — LANG83 PR7d — `Trap.Unbound`

- No code change: the trap message comes from
  `exception_kind::trap_kind_name`, so kind 7's module-local
  `@__iir_trap_msg.7` now holds `trap: Trap.Unbound\n` (was
  `trap: Trap.ReferenceError\n`) after LANG83 PR7d renamed the kind.

