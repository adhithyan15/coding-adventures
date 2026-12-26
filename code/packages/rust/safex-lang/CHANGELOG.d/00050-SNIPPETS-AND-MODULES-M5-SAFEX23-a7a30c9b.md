## Snippets and modules (M5, SAFEX23)

- `snippet`, `private`, formals, `use … from`, `use … as` and the `safex 1`
  line, linked into an ordinary pattern before any check.
- An injected `ModuleLoader` (with `MemoryLoader`), `Lock` pinning by SHA-256,
  and the module budgets (`Options::modules`).
- `compile_with`, `explain_with`, `check_snippet` and `lower_ir`.
- Sizes are computed before anything is built; cycles are found before
  substitution.
- Diagnostics `SFX-COMP-*` and `SFX-MOD-*`, naming the module and the path of
  uses.
- New `Diagnostic::origin`, `Diagnostics::render`; `ast::File` gains
  `version`, `imports` and `snippets`, and `StepKind` gains `Use`.
