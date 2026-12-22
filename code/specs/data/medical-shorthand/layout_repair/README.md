# Layout repair v2

Development-driven data intervention for the existing 233,875-parameter local
byte reader. The renderer varies complete scope/time/phrase field order and
internal versus inter-clause separators, checks intended labels independently
from finished clause text, and retains exact whole-clause byte evidence.
See [the specification](../../../ADJ-LAYOUT-REPAIR-CURRICULUM-V2.md).
The [completed experiment](../evidence/layout-repair-v2/README.md) retains actual
CPU training, all final predictions, reader bytes, native replay and remaining
unfamiliar-layout errors. Raw and CPU-grounded results are reported separately.

The adapter preserves original-million data and all prior target TRAIN bytes.
Prior dev/test remain exclusions and exposed regression endpoints. New dev/test
are fixed before training, with seen-layout, novel-composition and original
grammar strata. Shared components and synthetic labels limit all accuracy claims.

From the parent medical-shorthand directory:

```sh
python -m layout_repair.app /private/original /private/prior-targets /private/repair-targets
JAX_PLATFORMS=cpu OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=4 \
  XLA_FLAGS='--xla_cpu_multi_thread_eigen=false intra_op_parallelism_threads=4' \
  python -m layout_repair.train /private/original /private/repair-targets \
  /private/original-run /private/v1-selected-reader /private/v2-training \
  --allow-assistant-synthetic
```

Defaults add 200,000 new notes to 100,000 retained targets. The CPU trainer sees
all million originals plus all 300,000 targets, then 100,000 rehearsal draws:
43,750 batch-32 updates; coverage selection starts at 40,625. Warm start resets
AdamW. Exact resume uses unchanged runtime/config with `--resume` and a fresh
output root. All inputs/code/cache hashes remain bound. No imported globals are
replaced: the adapter is injected explicitly into the existing trainer.

No clinical rules, vocabulary, decoder or CPU normalizer change. These are
assistant-authored unreviewed notes, not patient records or clinical labels.
Generated capability interfaces and full transitive effect analysis remain
gaps. The existing numerical dependency-admission blocker remains in force.
