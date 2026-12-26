## Unreleased — LANG108 CO06 — call_builtin is refused

Every `call_builtin` used to become a bare `Syscall` that named neither the builtin nor its arguments. It is now a `CIRLoweringError` that names it.

