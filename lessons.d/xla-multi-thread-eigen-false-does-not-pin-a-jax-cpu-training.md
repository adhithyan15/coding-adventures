---
category: Python
---

# XLA multi_thread_eigen=false does not pin a JAX CPU training process to one core; pin with taskset when a thread budget applies

**What went wrong.** Two ADJ106 training runs were launched with the ADJ103 recipe (`XLA_FLAGS=--xla_cpu_multi_thread_eigen=false intra_op_parallelism_threads=1`, `OMP_NUM_THREADS=1`) under a three-thread budget. `ps` showed about 30 threads and 150-160 % CPU per process: those flags make the numerics deterministic, they do not bound the number of OS threads XLA uses for its runtime.

**Fix.** Pin each run with `taskset -a -cp <core> <pid>` (or start it under `taskset -c`). Determinism is unaffected because it comes from the eigen flag, not from the core count.

**Rule.** When a CPU budget applies, enforce it with the OS (`taskset`, cgroups) and verify with `ps -o pcpu,nlwp`; do not infer it from library flags.
