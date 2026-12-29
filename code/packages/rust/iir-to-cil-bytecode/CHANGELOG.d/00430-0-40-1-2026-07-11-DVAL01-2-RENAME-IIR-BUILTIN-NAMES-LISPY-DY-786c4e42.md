## 0.40.1 - 2026-07-11 (DVAL01-2: rename IIR builtin names lispy_* -> dyn_*)

DVAL01-2: the CIL structural lowering's references to the `lispy_cons` IIR name are renamed to `dyn_cons` (heap builtins are handled structurally; the name only appears in a comment + a lowering test). Pure rename.

