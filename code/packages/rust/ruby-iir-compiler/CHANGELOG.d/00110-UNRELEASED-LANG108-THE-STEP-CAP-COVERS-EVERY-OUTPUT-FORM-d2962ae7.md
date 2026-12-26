## Unreleased — 2026-12-26 — LANG108: the step cap covers every output form

`MAX_VM_STEPS` is now `MAX_IIR_INSTRUCTIONS × (1 + 1,024)`. The old cap, one million and one, clamped the per-form allowance away, so about 3,270 nineteen-digit `puts` arguments (which fit in 64 KiB) ran out of steps.

