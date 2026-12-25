## 0.4.0 — user-defined exception-class ancestry (E2)

The backend now threads user `class Child < Parent` inheritance edges into the
exception matcher, so a `rescue StandardError` catches a raised user
`MyErr < StandardError` — not just built-in subclasses.

- **Emit.** For any module that uses `Feature::Exceptions` **and** declares at
  least one class with a superclass, the emitter collects every
  `Stmt::ClassDef { name, superclass: Some(sc) }` pair (walking nested class /
  module / try / loop bodies) and emits a single program-init
  `__SirExc.registerAncestry({"MyErr": "StandardError", …})` call, placed after
  the runtime imports and before any function or `main` runs. Modules with no
  superclass edge emit no registration (no empty, meaningless call).
- Built-in matching is unchanged; user edges are purely additive. Requires
  `@coding-adventures/sir-runtime-exceptions >= 0.2.0`.

