## 0.21.0 - 2026-07-11 (DVAL01-3: producer-agnostic DynValue classification)

DVAL01-3 (spec DVAL01 §3.3): `dyn_repr` now seeds its "boxed register" set from
**any op whose result type is a `DynValue`** (`any` / `ref<any>`) — not from a
hard-coded lisp-builtin allow-list. A register holds a tagged word because of
*what it is*, so a boxed **arithmetic** result (`dyn_box_int`, typed `ref<any>`)
is exit-unboxed exactly like a `dyn_car` result — the concrete generalisation
that unblocks dynamic arithmetic on native/LLVM (E6d-2b). The seed is gated on
`is_lisp` (Twig/Nib use `any` as a pre-resolution placeholder on ordinary
machine values, so seeding on the hint outside a dynamic module would mis-box
them). Strict superset of the old seeds, so existing lisp programs are
unaffected. New tests: a boxed non-cons DynValue is exit-unboxed; a Twig `any`
module is a no-op.



