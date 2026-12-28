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

## Historical evidence storage

Bulk historical datasets, weights and recorded outputs live in the public
[Hugging Face evidence dataset](https://huggingface.co/datasets/adhithyan15/medical-byte-reader-evidence/tree/7acc4845ec37b6572f63a08d46add9c660e16250).
Pin commit `7acc4845ec37b6572f63a08d46add9c660e16250` and archive SHA256
`a83c14386aeba9fd744b654afe3eca1e3a9c07d1c5e2586882f1cce55a3855c7`.
Materialize evidence explicitly for historical replay; this code PR does not
fetch it or install numerical dependencies in CI. The tiny fixture-based tests
use the baseline already retained in this repository.
