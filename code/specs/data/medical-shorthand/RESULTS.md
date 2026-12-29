# First live local demonstration

The subsequent trainable-reader and shared-rulebook experiments are recorded in
[pointer-2026/RESULTS.md](evidence/pointer-2026/RESULTS.md), including negative
generalization results, an observed rulebook scope defect and CPU correction.
This page preserves the original local-teacher demonstration.

## Source and extraction

The test-only note was:

```text
c/o CP; no SOB; poss PNA; PNA?
```

The pinned local Phi-4-mini Q4_K_M teacher produced **all four expected items in
one v2 extraction attempt**, without editing its completion. The expected
semantics were checked against the separately authored test fixture. This is
one demonstration, not a generalization benchmark or a trained tiny student.

| Exact source bytes | Kind | Interpretation |
|---|---|---|
| `[0,6)` `c/o CP` | fact | patient, chest pain, affirmed, current |
| `[8,14)` `no SOB` | fact | patient, shortness of breath, denied, current |
| `[16,24)` `poss PNA` | uncertainty | patient, pneumonia, possible, current |
| `[26,30)` `PNA?` | query | pneumonia status, unknown polarity/certainty |

The original LF and separators remain in [source.bin](evidence/live-v2/source.bin).
Quotes and offsets are computed against those bytes, not normalized prose.
The source is an assistant-authored infrastructure test note, explicitly marked
**ineligible for training**; it is separate from the local-model-rendered
synthetic pipeline.

## Native CPU result

The [emitted ADJ program](evidence/live-v2/program.adj) was executed by the existing
Rust ADJ engine. It derived the clarification need and open question through
the pinned workflow rules. The query for a certain pneumonia finding abstained:
the only available disease evidence was explicitly possible.

[Native verification](evidence/live-v2/verification.json) reports:

- `fully_verified: true`;
- six fully verified proofs;
- ten rechecked steps and ten successful quote checks, including repeated use
  of the same source/policy spans in different proof chains;
- no truncated queries.

The [explanation](evidence/live-v2/explanation.txt) is the engine's proof rendering,
not a second model's rationale. Its policy rules concern clarification only;
no medical diagnosis or treatment rule was invented for this demonstration.

## Replay and offline execution

The recorded, unchanged model completion was compiled into the final CPU bundle
in a fresh invocation of the current implementation. The bundle contains
[producer metadata](evidence/live-v2/producer.json) and a
[content/software/executable manifest](evidence/live-v2/manifest.json).

Fresh replay reproduced `result.json`, `verification.json` and
`explanation.txt` **byte for byte with zero model calls**. Replay also passed
under the Linux socket-denial harness. Socket creation was independently
observed to fail with `PermissionError`. The local v2 model extraction itself
was launched under that same harness with already-installed local weights.
These are Linux offline checks, not Mac deployment certification.

## What the experiments changed

Initial v1 local runs demonstrated that exact byte anchors can coexist with a
wrong interpretation: the model gave a question the `denied` polarity. Those
outputs were not repaired or used as training data. The v2 contract gives
questions unknown polarity and lets ADJ retrieve the polarity of grounded
findings. Explicit-negative, positive and historical/current regression tests
cover this distinction. An obsolete v1 synthetic pilot was stopped when its
contract changed; its run configuration/interruption record remain local.

The native integration also exposed and fixed `adj-verify` sending binding
recall queries through the likelihood-ratio differential, which added empty
placeholder proofs and prevented an honest full-verification verdict.

## Checks

The final implementation passed 52 Python tests with 84% combined coverage
(pure core: 98%), 25 targeted Rust regression tests, Ruff, the capability
manifest schema check, 27 lightweight CI contract/adapter tests and 17
portfolio-registry tests. Security review passed after private-file, split
identity, question representation and startup software-pin fixes.

## Completed synthetic pilot

The separate local-model-rendered pilot completed: **one attempted case, zero
review candidates, one rejection, zero training exports**. Its
[record](evidence/synthetic-pilot-v2/cases/000000/s117-000000000/record.json),
[source](evidence/synthetic-pilot-v2/cases/000000/s117-000000000/source.bin),
render/extraction metadata, specification and native bundle are retained.
The original software pins are preserved; the
[historical replay instructions](evidence/synthetic-pilot-v2/REPLAY.md) identify
the exact implementation tree rather than rewriting the recorded experiment
to match a newer adapter.

The model labelled the possible asthma finding as `symptom` rather than
`condition`. It also omitted four parenthesized time qualifiers from its cited
spans after three attempts. The qualifiers remained explicit uninterpreted
fragments, causing completeness to fail. The CPU proof and literal byte checks
still verified: that confirms the narrow nature of those checks, not semantic
extraction correctness. The comparison/completeness gates rejected the case.

The renderer's "Asthma status unknown" also warrants human review of whether
the intended question was actually expressed. No label was corrected by hand
or promoted into gold. One rejected case is a pipeline smoke test, not an
acceptance-rate estimate or a model-quality benchmark.

The [paper protocol](PAPER_PROTOCOL.md) defines the medical screening study,
frontier comparisons, shared rulebook CAS and correction-locality experiments
still needed to support the intended research claims.

## Declarative model registry

A pre-publication policy check found the dynamic teacher-loader registration
in `sys.modules`. The adapter now reads the same model identities from a
versioned JSON registry and includes those bytes in its software fingerprint.
The unchanged live completion was compiled and replayed with the new current
CPU implementation. The rejected experiment retains its original run and
bundle manifests and was replayed separately with its original source tree.
