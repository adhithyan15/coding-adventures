---
category: Native extensions & FFI
---

# Bound local model threads by the allocated CPU set before scaling generation

The local Phi-4-mini collection run requested eight inference threads while
`/proc/self/status` granted this process CPUs 0–4. It used several CPU cores for
over four minutes without completing the first short rendering. That run was
stopped with its ledger preserved. A four-thread run completed multiple clauses
in the next few minutes. This is a small diagnostic observation, not a controlled
throughput benchmark or proof that oversubscription explains every delay.

Before starting a large local generation job, inspect the allocated CPU set,
choose a thread count within it, and measure completed accepted records. Report
rejected records and prompt-processing cost too. Host machine core counts and
raw token counts do not establish usable-data throughput.
