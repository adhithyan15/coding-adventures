# Synthetic emergency department intake experiment

This pilot studies one encounter at ED arrival. Short intake notes make it possible to isolate routing, byte extraction, and execution errors. A later hospital handoff study can introduce multiple authors, changing observations, and pending work. The triage model in this experiment dispatches readers. Clinical triage acuity and care decisions are outside the study. [Emergency Severity Index handbook](https://d1w2w5dpazlk1u.cloudfront.net/ENA/pdf/729e51c2-2e61-4a39-ba83-441d729c71d1.pdf), [AHRQ handoff primer](https://psnet.ahrq.gov/primer/handoffs).

## Train and run on CPU

Run from `code/programs/python/adj-er-research` with Python 3.12 and uv. Use a trusted Rust `adj-lang-cli` executable. The original run used [revision 153ddb1](https://github.com/adhithyan15/coding-adventures/tree/153ddb14f32e057d6f71bb45a67d33c54ace94c4/code/packages/rust/adj-lang-cli). Set `ADJ_LANG_CLI` to its absolute path before running BUILD to include native replay tests.

```sh
export ADJ_LANG_CLI=/absolute/path/to/adj-lang-cli
bash -e BUILD
export PYTHONPATH="src:../../../packages/python/multi-directed-graph/src:../../../packages/python/neural-network/src:../../../packages/python/neural-graph-vm/src"
.venv/bin/python -m adj_er_research.train
.venv/bin/python -m adj_er_research.adj --adj-cli "$ADJ_LANG_CLI" demo \
  --limits 1 4 --output run/demo
.venv/bin/python -m adj_er_research.evaluate_adj --adj-cli "$ADJ_LANG_CLI" \
  --output run/adj_metrics.json
```

BUILD creates a fresh local `.venv`, runs a VM smoke test and a reduced training experiment, then checks the source with Ruff. It uses local sibling packages. The VM loader checks all four source hashes against [the pinned NN58 revision](https://github.com/adhithyan15/coding-adventures/tree/cd25f1c959038d253d99e8a5962073ce7cfae4cd/code/packages/python/neural-graph-vm). For a standalone checkout without those siblings, use the explicit installer in a clean Python 3.12 environment. This is the only command that downloads VM sources.

```sh
PYTHONPATH=src python -m adj_er_research.install_vm
export PYTHONPATH="src:.vm-source"
python -m adj_er_research.vm_head
python -m adj_er_research.train
```

This ER experiment uses the pinned scalar NN58 Neural VM for affine forward and backward passes, loss, and every SGD update in 34 heads. Host code counts class-conditional byte n-grams, derives one scalar per head, selects samples, and chooses thresholds on DEV. Each fit checks the exported coefficients against a restored VM checkpoint. At inference the CPU evaluates the exported affine scores. A router stays resident and four independent JSON weight files page in under an LRU cap. The researchers can replace the readers while retaining the same ADJ programs and evaluation harness. [Neural VM head](src/adj_er_research/vm_head.py), [training](src/adj_er_research/train.py), [pool](src/adj_er_research/pool.py).

## Trace an exported head

Pass original bytes, one already-loaded router or expert head, and the candidate
byte interval to `trace_head`. It returns the probe, affine score, threshold
margin, and one term per distinct n-gram. Each term records every occurrence.
Raw intervals use the full note's byte coordinates, including collapsed runs of
digits and whitespace. The occurrence flags identify the artificial spaces at
the fragment edges.

```python
from math import fsum

from adj_er_research.affine_trace import reconstruct_score, trace_head
from adj_er_research.schema import candidates

raw = "Résumé · sample 012  034".encode("utf-8")
fragment = list(candidates(raw))[-1]
selected_heads = {
    "a": {"ngrams": {"2320": 0.75}, "weight": 1.5, "bias": 0.2, "threshold": 0.1},
    "b": {"ngrams": {"2320": 0.25}, "weight": 1.0, "bias": 0.3, "threshold": 0.2},
}
target = {"a": 1.0, "b": -1.0}
traces = {label: trace_head(raw, selected_heads[label], span=fragment) for label in target}
projected_margin = fsum(
    factor * (reconstruct_score(traces[label]) - traces[label]["threshold"])
    for label, factor in target.items()
)
```

For a projected n-gram term, weight each head's term for that gram by its
target coefficient and add them. Use `reconstruct_score` for the exact score
reduction before subtracting the threshold. Displayed weighted terms have
individual rounding and repeated occurrences share one feature contribution.
The trace is an opt-in audit over caller-supplied values and leaves inference
and paging state untouched.

## Replay and test missing evidence

Each demo request emits the original UTF-8 text, `evidence.json` with source hashes and spans, the executable `case.adj`, and native proof steps. The Python bridge compiles inferred observations into `finding(field, value)` relations. The official Rust CLI derives the research hypotheses, uncertainties, and evidence requests. Each inference is over one synthetic encounter.

```sh
.venv/bin/python -m adj_er_research.adj --adj-cli "$ADJ_LANG_CLI" counterfactual \
  --output run/counterfactual
.venv/bin/python -m adj_er_research.adj --adj-cli "$ADJ_LANG_CLI" replay \
  run/counterfactual/before/case.adj
.venv/bin/python -m adj_er_research.adj --adj-cli "$ADJ_LANG_CLI" sensitivity \
  run/counterfactual/before --output run/alternatives
```

The control starts with a cited confusion finding. ADJ reports `missing_glucose` and `document_glucose`. Adding the synthetic low-glucose finding from a second cited source yields `possible_hypoglycemia` and clears the glucose gap. Sensitivity tests each definite value for the unresolved field in a separate saved program and reports which assumptions change the hypothesis set. The original case stays as an audit record and each hypothetical input is labeled `assumption.txt`. These commands use zero model calls. The clinical labels are experimental hypotheses. The follow-ups request missing documentation and support synthetic evaluation. [Rulebook and clinical sources](src/adj_er_research/rules/README.md).

## Pilot results

Default generation creates 48,000 TRAIN, 4,000 DEV and 8,000 TEST notes across 15 scenario families. The splits use disjoint evidence phrases and separate layout variants. Within-split combinations repeat. The run had 36,753 distinct TRAIN, 3,359 distinct DEV and 6,216 distinct TEST texts. Scenarios are shared across splits. All inputs were generated for this project. The dataset uses a narrow grammar with one evidence phrase per candidate fragment and occasional history and family distractors.

Native arm64 macOS on the M2 Max ran 557,056 NN58 optimizer updates. Generating the data, fitting the five models, and scoring both routing policies took 40.8 seconds with Python 3.12.13 and NumPy 2.2.6. An independent repeat matched the SHA-256 hashes of all three splits, all five weight files, and the metrics file.

| TEST metric | Learned routing | Always run all four |
| --- | ---: | ---: |
| Expert calls | 19,973 | 32,000 |
| Exact finding and byte-span sets | 314/8,000 | 0/8,000 |
| Exact ADJ hypothesis sets | 5,800/8,000 | 5,800/8,000 |
| Exact ADJ hypothesis, uncertainty, and follow-up sets | 499/8,000 | 77/8,000 |
| Notes with any extra hypothesis | 226 | 226 |

The native ADJ target is the same frozen rulebook fed the gold synthetic findings. Evaluation reused output label sets for identical semantic findings across notes. It executed 326 distinct native ADJ inputs. Separately, nine fresh demo executions checked citation provenance with the original byte spans. The rule harness passed 35 targeted cases. The independent stress oracle matched 144 executions and 1,404 proofs across both fact orders. No interpreter bug was found in these probes.

This run identifies the readers as the bottleneck. Learned routing saved 37.6% of expert calls and matched the always-all run on exact positive findings and the count of exact hypothesis sets. Even so, the learned route produced 17,937 extra or incorrect findings across TEST. A citation can point to the bytes the model read while the finding itself is wrong. Historical mentions, explicit uncertainty, and handwritten abbreviations remain hard for the current feature representation. These results measure agreement on synthetic cases. They provide no estimate of diagnostic performance on real ED notes.

The [extraction metrics](baseline/metrics.json) and [ADJ agreement metrics](baseline/adj_metrics.json) record the original run. This port computes DEV thresholds with a standard-library sort over complete score groups. An optional test checks parity with the original NumPy implementation when NumPy is installed. Generated splits, weights and fresh reports stay under `run/`. The wheel includes the rulebook and code only.

## Scope and limits

Use trusted working directories, interpreter binaries and experiment inputs. The application reads and writes native files, invokes the selected CLI and verifies source hashes. These checks provide reproducibility and do not isolate the process. All encounters are synthetic. Do not use this program for patient care.
