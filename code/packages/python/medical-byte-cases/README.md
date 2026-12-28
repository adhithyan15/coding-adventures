# Byte-safe case and cohort contracts

Portable, standard-library-only research contracts extracted from the active
medical byte-reader improvement effort. Related GitHub issues: #23821, #23825.

```python
from medical_byte_cases import Span, augment, semantic_key

example = augment("é: fever", (Span(4, 9, "fever"),), "upper")
assert example.text == "é: FEVER"
assert example.spans[0].start == 4
```

Use `semantic_key` for a nonempty list of seven-attribute frames; IDs,
spelling and byte coordinates do not contribute. Repeated frames do contribute.
For an explicitly nonasserted quoted-concept pair, use `negative_pair_key` on
its two canonical `(predicate, value)` identities. Empty positive lists and
same-concept pairs fail. `partition` assigns the semantic key before rendering.
These identities cannot decide clinical truth or whether arbitrary text is a
negative; that contract and source label validation belong to the caller.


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
