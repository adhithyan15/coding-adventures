## Unreleased — LANG83 PR7d — `Trap.Unbound`

- No code change: `TRAP 7` reports its kind through
  `exception_kind::trap_kind_name`, so the error slot now reads
  `trap: Trap.Unbound` (was `trap: Trap.ReferenceError`) after LANG83 PR7d
  renamed the kind.

