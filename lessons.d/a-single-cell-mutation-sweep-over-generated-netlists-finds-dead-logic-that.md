---
category: Testing & coverage
---

# A single-cell mutation sweep over generated netlists finds dead logic that functional tests cannot; run the oracle-heavy suites in --release

Exhaustive and seeded functional checks all passed while the ALU, PC and kit stack still carried cells whose output nothing observed (an unused CLB line, a top carry, unused pointer carries). Retyping each cell in turn and requiring a failing check exposed them; fix by not generating the cell, or report it if it lives in the kit. Also: the intel4004-gatelevel oracle simulates every flop in software, so 10k-cycle x 64-lane suites take minutes in debug; BUILD runs them with --release and keeps only the hostile tests in debug (overflow checks). For llvm-cov use the llvm-profdata that matches rustc (llvm-tools), not the system one.
