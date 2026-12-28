# Pool of Experts rehearsal and retention

Portable, standard-library-only research contracts extracted from the active
medical byte-reader improvement effort. Related GitHub issues: #23823.

```python
import random
from medical_poe_retention import plan

rng = random.Random(19463)
def permutation(values):
    values = list(values)
    rng.shuffle(values)
    return values

def repeats(values, count):
    return [rng.choice(values) for _ in range(count)]

schedule = plan((True, False), (True, False), permutation, repeats,
                steps=3, batch_size=4)
assert schedule.coverage_step == 1
```

Flags describe whether a note has gold frames, including denials and questions.
A denied fact is positive supervision; a nonasserted index mention can be empty
only under an independently checked source contract. All four pools must exist.
The first complete pass is followed by accepted-positive, accepted-positive,
accepted-negative, new-positive and new-negative batches. Alignment repeats are
real draws explicitly counted, never new unique examples. Injected callbacks
are trusted caller authority; returned permutations/draws are validated.

`retained` needs positive F1 and all four aligned nonempty negative populations.
It rejects missing counts and separate clinical regressions even if aggregate
negative behavior appears acceptable. The numerical rate comparison is exact.
It is a parent-relative retention test, not an absolute clinical quality target.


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
