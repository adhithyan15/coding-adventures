# Strict positive-only reader selection

Portable, standard-library-only research contracts extracted from the active
medical byte-reader improvement effort. Related GitHub issues: #23847, #23845, #23846.

Build immutable `Note` values from source-checked per-note strict-joint scores.
Each note has a unique ID, underlying scenario group, stratum, correct, gold and
predicted frame counts. Call `assess(parent, candidate, complete_coverage=True,
resample=...)`; the callback returns one with-replacement list of group indices.
The caller owns/records its RNG and must bind observations to verified models
and source populations. Query/denial gold frames are positive notes.

Fresh strata are `fresh:original`, `fresh:lower`, `fresh:upper`, `fresh:mixed`.
The assessment retains overall and positive-only non-target F1, checks negative
FPR separately, then checks uppercase improvement/gap and1,000 paired cluster
resamples. Bounds use linear-interpolation quantiles and require128 underlying
positive groups. Case variants are not treated as independent evidence.

The key counterexample eliminates negative false positives while losing positive
facts. Overall F1 improves, but the positive-only gate fails. Missing populations,
changed gold IDs/groups, bad counts and corrupted resampling draws fail closed.
A parent with zero general-grammar F1 or100% negative FPR makes relative checks
weak; these baselines never imply absolute performance or clinical validity.


## Run checks

```sh
PYTHONPATH=src python3 -S -m unittest discover -s tests -v
```

The BUILD entry point runs with site packages disabled. Runtime dependencies and
OS capabilities are empty. Standard CI never installs NumPy, JAX, Torch or model
assets for these checks. Ruff and branch coverage are separate development
checks using an already provisioned development environment.

## Scope and provenance

SOURCE_PROVENANCE.json records the exact local research source hashes from
which these contracts were extracted. The running U1/BERT source epochs, data,
optimizers and accepted model artifacts are unchanged. This portable port is
not wired into those frozen processes; in particular its caller-supplied RNG
is not a claim of NumPy-identical historical sampling or resume compatibility.

Bulk corpora, predictions, checkpoints and model weights are excluded from this
PR. Passing these contract tests is neither neural training qualification nor a
promotion decision. Source/data adapters and the unqualified PoE full trainer/
finisher remain separate work tracked in #23828; they must be reviewed and
qualified before any later run/release. The published tiny-v2 remains unchanged.
All current model measurements are bounded synthetic evidence, not clinical
validation. This package has no publication, network, model-loading or TEST-file
operation. Inputs/results carry no authority to perform those operations.

## Separate final evidence audit

`acceptance.audit_final_evidence` audits a SHA-bound, already selected candidate
without loading models or heldouts, searching alternatives or promoting weights.
It requires an exact frozen historical-stratum matrix and512positive/128negative
distinct source groups in each fresh case form, all original raw U1 criteria,
independent grounded positive/negative diagnostics and complete per-note citation,
label, boundary and confidence audit flags. Negative-only historical strata have
negative retention checks; they are not mislabeled missing positive populations.

Resource evidence preserves architecture/schema/decoder identity, parameter and
tensor counts and the32MiB weight budget. The240paired calls after8warmups
report p50/p95 changes. Grounded positive/negative changes are also diagnostics;
this component does not invent new post-training admission thresholds. The
application must map and independently verify every original pipeline/resource
requirement. Missing verification rejects. Historical unpaired timings are reports,
not acceptance thresholds. Raw U1 criteria remain unchanged.

A ticket and audit flags are **claims supplied by a trusted application**, not
cryptographic attestations or proof that the evidence is true. The application
must independently verify strict DEV selection, complete training, exact sources,
gold labels, identical grounder, actual quote offsets, confidence/boundary audits,
measurement provenance and one-shot TEST execution. This component passing is not
full finisher qualification or permission to read TEST, train, publish or promote.
The active frozen U1/BERT processes, accepted/public models and thresholds remain
unchanged. Full application/finishing qualification remains #23821/#23828.

`confidence.span_confidence` reconstructs a raw accepted span's frozen decoder
minimum attribute/BIO posterior from bounded finite logits and original argmax
indices. Grounded label substitutions fail the raw-label check. This is a neural
audit diagnostic, not calibrated clinical confidence. It does not choose spans,
change decoding/thresholds or load a model. Compatibility was independently
checked on4already-exposed DEV notes/5accepted spans; fresh TEST was untouched.
