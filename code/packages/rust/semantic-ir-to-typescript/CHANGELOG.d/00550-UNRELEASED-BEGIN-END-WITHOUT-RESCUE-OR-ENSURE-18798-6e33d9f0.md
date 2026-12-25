## Unreleased — begin ... end without rescue or ensure (#18798)

- **Inline `Stmt::TryCatch` when empty.** In `emit_stmt`, when `rescues.is_empty() && ensure_body.is_none()`, statements in `body` are emitted inline via `emit_stmt_block`, avoiding invalid bare `try { }` blocks without catch or finally.


