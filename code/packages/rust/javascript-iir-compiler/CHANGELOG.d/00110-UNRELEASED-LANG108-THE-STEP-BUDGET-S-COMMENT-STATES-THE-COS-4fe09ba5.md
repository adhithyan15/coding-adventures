## Unreleased — 2026-12-26 — LANG108: the step budget's comment states the cost of a lowered putchar

No behaviour change. The comment on `MAX_VM_STEPS` still described `putchar` as one step. It is now a core prelude call of about 5 steps; the dearest accepted programs stay under the 4,194,304 budget (2.5 million measured, 3.3 million in review). The largest-program test also runs the dearest line shape.

