## Unreleased — LANG83 PR7d — `Trap.Unbound`

- `trap` validates its kind with `exception_kind::is_trap_kind` (LANG83 PR7d
  removed `is_registered_trap_kind` with the empty `LANGUAGE_TRAP_KINDS`
  table); the accepted set is unchanged. Kind 7 is now `Trap.Unbound`, so the
  `erlang:error/1` reason atom is `'Trap.Unbound'` (was
  `'Trap.ReferenceError'`).

