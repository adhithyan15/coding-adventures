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
