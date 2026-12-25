# Recorded bounded MYCIN research demonstration

The new path is working end to end over the existing meningitis and bloodstream
libraries. This is engineering evidence over assistant-authored synthetic data,
**not clinical validation or frontier-model parity**. Clinical rules/formularies
remain unconfirmed; LR scores are uncalibrated and dose windows illustrative.

## Measured reader results

The reader has **233,875 parameters**, a 128-byte context and **944,596-byte**
numeric weights. It was adapted from the existing synthetic reader for 2,000
CPU updates, batch size 16, on 30,000 distinct MYCIN training notes, with 256
development and 256 test notes. Development selected step 2,000 and threshold
0.5. Generation uses 58 concepts and 16 realization families; test families
are held out, while vocabulary and phrase components are shared.

| Test measurement (256 notes) | Raw neural output | Explicit CPU alias grounding |
|---|---:|---:|
| Exact interpretation/span F1 | 81.91% | 90.73% |
| Precision | 84.06% | 93.12% |
| Recall | 79.86% | 88.47% |
| Whole-note exact | 163/256 (63.67%) | 199/256 (77.73%) |
| Correct complete frames | 464/581 | 514/581 |

All emitted spans round-trip to original bytes. That does not mean every span
or interpretation is correct: the raw reader found 552 exact gold spans out of
581, and substantial omissions/state errors remain. The CPU stage changes only
canonical entity/relation IDs using its saved literal table; it does not repair
subject, time, negation or certainty using reference labels. Both outputs and
every reference are in `evaluation/predictions.json`. No oracle substitution
or success filtering occurred. Peak evaluator RSS was **39,149,568 bytes** on
the Linux host, with no JAX loaded. This is not a Mac benchmark.

## Demonstrated consultation behavior

`summary.json` records **5/5 fixed development controls** matching intended
active observations: meningitis, bacteremia, family/history/query exclusion,
conflicting Gram-stain results, and correlated CSF chemistry. These are small
development controls, not an independent clinical test set.

The saved sessions also demonstrate:

- Native differential/organism proofs with exact archived rulebook statements
  at inferred trust, and patient findings tied to original source bytes.
- Grouped CPU questions with all counterfactual outcomes kept out of evidence.
- Typed unavailable answers and explicit conflict correction at zero new model
  calls. Unavailable does not become negative and is not asked again.
- Native combination coverage, explicit exclusions/resistance constraints and
  illustrative dose feasibility. Missing context or uncertain evidence withholds
  candidate output; no result is a prescription.
- A zero-inference rulebook revision: the illustrative dependency change moves
  the bacterial score from **0.9995361509884888 to 0.775169661806003**. The current
  gate consequently withholds candidate coverage. This is not probability
  calibration or evidence that either conclusion is clinically correct.
- Exact replay of the final **28 programs** in a fresh socket-denied process,
  using system Python without NumPy/JAX/model initialization. The extracted
  frozen-runtime package independently passed the same check.

There is no dependency-indexed automatic migration of all past cases yet.
Revisions explicitly create child sessions; unchanged evidence is reused and
the old asset/version remains available.

## Inspect and replay

`selected-traces/` exposes reports, native programs/results/explanations and
literal verification without extracting an archive. `consultations.zip` contains
all nine complete sessions and their CAS objects. `frozen-runtime.zip` contains
the exact Python sources and terminology used for their recorded code pins.
`ARTIFACTS.json` lists hashes/lengths for the evidence files.

**Replaying the saved sessions needs the frozen runtime.** The committed
`mycin_session/app.py`, `therapy.py` and `required_capabilities.json` differ
from `frozen-runtime.zip`, so the current code does not match the saved code
pins.

On Linux, extract into a **fresh private directory**. The native binaries are
not redistributed; use the recorded local build with these SHA-256 identities:

```text
adj-lang-cli 1487632ab56125760592591eef1028876b2871aefcb6f23170fef93522622fa0
adj-verify   51d19f87ac0fe0931b139b7e1fd1a8abe9fcd2281b1dedc64d4eaa318a2d0fd7
```

```sh
umask 077
mkdir /private/fresh-mycin-replay
cd /private/fresh-mycin-replay
unzip /path/to/frozen-runtime.zip -d runtime
unzip /path/to/consultations.zip -d sessions
cd runtime
python3 offline.py python3 -m mycin_session.app \
  --cli /path/to/pinned/adj-lang-cli --verify /path/to/pinned/adj-verify \
  replay ../sessions/revised
```

Expected: `replayed: true`, `model_calls: 0`, `neural_runtime_loaded: false`,
manifest `2f76e77a18614343aef5ec7f759448dc11f059cc223a43ef30455c37cf4d6ab2`.
CAS directories must be private (0700); arbitrary archive extraction defaults
may need correcting. Changed code or binaries fail closed rather than silently
claiming replay. The recorded binaries/offline enforcement are Linux-specific.
A Mac build creates a new executable epoch and new sessions; Mac operation and
training speed have not been measured here.

## Source epochs and reproducibility

The consultation implementation was committed in `296bf99fb0` and synchronized
with main in `687eb063ed`; exact file identities are saved in each session and
the frozen runtime. The spec was committed first in `b4870be458`.
These three commits are on the branch `feat/mycin-byte-grounded-consultation`
(pull request #22124), which is kept; they are not reachable from `main` after
the squash merges that split that pull request.
`corpus-manifest.json`, `training-report.json`, `training.log`, reader manifests
and the evaluation retain the actual dataset/parent/checkpoint identities.
The complete corpus is in the separate downloadable training/replay kit;
`*-sample.jsonl` files are previews, not substitutes for that training set.

Projection-only security improvements followed corpus generation. The four
exact generator files are therefore retained separately in
`corpus-generation-source/mycin_session/`; every byte was checked against the
original corpus manifest's recorded code hash. To regenerate that exact epoch,
use those files in a **separate copy** of the frozen runtime with the unchanged
parent renderer sources, then run `python -m mycin_session.data` with the saved
settings. New generation using current projection code has a new manifest code
identity, even when the rendered records are identical.

`superseded-draft-probe/` retains an integration failure: reading only the draft
restored a single-agent coverage edge the old gate had removed. The final
loader archives both sources and preserves the existing gated accepted edges;
the selected traces now show the combination. These old probe outputs are not
a complete replay epoch and are not passing clinical evidence.

See [the executable workflow](../../mycin_session/README.md),
[focused clinical review](../../mycin_session/CLINICAL_REVIEW.md) and the
[prospective paper protocol](../../PAPER_PROTOCOL.md). Native proofs and CAS
identity do not supply clinical validity, package authentication, calibrated
uncertainty, regulatory compliance or complete host confinement.
