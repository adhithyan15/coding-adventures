# Optional local numerical qualification

Numerical packages are optional local research tools. Standard medical CI does
not install them, and repository dependency allowlists are unchanged. See the
[boundary specification](../../ADJ-LOCAL-NUMERICAL-TOOLS.md). The
[pinned requirements](pointer/requirements-train.txt) describe the existing
isolated research environment, not a package/runtime or standard-CI dependency.
There is no automatic installation step.

Fresh reader inference requires NumPy 2.2.6. Training additionally uses JAX and
JAXlib 0.4.38, Optax 0.2.4 and Chex 0.1.90 plus their local transitive dependencies.
Pytest, coverage and Ruff in the same file are development tools. The CPU ADJ
reasoner, provenance checks and saved replay need no numerical package.

Use an explicitly selected, already provisioned private virtual environment.
For example, from this directory, set the executable to your own environment:

```sh
ADJ_LOCAL_PYTHON=/private/adj-research/bin/python
"$ADJ_LOCAL_PYTHON" -c 'import numpy, jax, jaxlib, optax, chex; print(numpy.__version__, jax.__version__, jaxlib.__version__, optax.__version__, chex.__version__)'
```

The full original numerical and native-reader qualification commands remain:

```sh
"$ADJ_LOCAL_PYTHON" -m unittest mycin_session.test_domain mycin_session.test_engine mycin_session.test_native -v
"$ADJ_LOCAL_PYTHON" -m unittest source_synth.test_source source_synth.test_training source_synth.test_refine -v
"$ADJ_LOCAL_PYTHON" -m unittest source_curriculum.test_data source_curriculum.test_training -v
"$ADJ_LOCAL_PYTHON" -m unittest layout_repair.test_data layout_repair.test_training -v
```

Build the existing ADJ binaries first for native tests; absent dependencies or
binaries fail normally. Tests never silently skip to turn a missing local
environment into qualification. Do not rebuild binaries used by saved case
epochs in place: use a separate checkout/target directory or preserve those
exact executables. Existing replay epochs pin binary hashes.

Standard CI instead runs the following without Python site packages, using its
own fresh native binary epoch:

```sh
python -S -m unittest test_medical_adj.CoreTests test_medical_adj.NativeTests test_medical_adj.ModelAdapterTests mycin_session.test_domain mycin_session.test_engine source_synth.test_source source_synth.test_refine -v
```

The portfolio helper additionally selects `layout_repair.test_data`, which runs
without site packages. `source_curriculum.test_data` imports NumPy and therefore
stays in the explicit local numerical suite above.

This verifies byte/data/domain/engine contracts and real native fixture replay.
It does not run neural inference, gradient training, optimizer resume or the
full native-reader consultation test. Those remain explicit local qualification.
The archived layout-repair-v2 experiment on Hugging Face retains actual
local training/resume and offline reader/replay evidence. Its admission-failure
record is historical: this later boundary change removes the proposed standard-CI
acquisition rather than approving numerical dependencies. Any future standard-CI
installation requires a separate dependency review.

Historical runtime trees are stored as verified archives. The storage-tooling
PR #23798 separately provides EVIDENCE_STORAGE.md and exact logical verification
before historical continuation.

## Hybrid split availability

The complete-coverage trainer and layout-repair adapter are one code-only PR.
Historical evidence is hosted at Hugging Face dataset commit
`7acc4845ec37b6572f63a08d46add9c660e16250`; explicitly obtain and verify the
archive using the independent artifact-reference PR before historical replay.
The optional evidence-storage CLI is delivered separately in PR #23798; commands
that use it require that PR. It is not imported by these curriculum tests.
This split changes no trained weights or numerical admission policy.
