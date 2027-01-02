# Dense-wire proof

Dense wire is a synthetic notation for testing native ADJ evidence composition.
This package checks the caller's UTF-8 byte ranges against the complete source,
writes an ADJ program in memory, and validates the original-byte citations in its
native reply. Routing and model prediction are upstream. The grammar and the
runtime contract are defined in [GRAMMAR.md](GRAMMAR.md) and the repository's
[DW01 specification](../../../specs/DW01-dense-wire-proof.md).

In ADJ, a report must match both target keys before its cells can support
evidence. Distinct states for the same field withhold that field, including when
the prediction omits the conflicting cell. Agreeing sites retain separate
witnesses. A model proposal must match the owner, field, state, and exact cell
to enter the canonical program. Uncertainty and cross-owner conjunctions carry
the source sites that support them. A conjunction is simply a pair of admitted
findings.

## Run with an explicit native ADJ executable

The host loads the bundled rules and binds an executor. This example uses a
temporary file and the offline CLI. Pass the absolute path to the vetted native
executable installed by your application.

```python
from importlib.resources import files
from pathlib import Path
from tempfile import TemporaryDirectory
import subprocess

from dense_wire_proof import run


def offline_cli(executable, program):
    with TemporaryDirectory() as directory:
        path = Path(directory) / "evidence.adj"
        path.write_text(program, encoding="utf-8")
        return subprocess.run(
            [executable, str(path)], check=True, capture_output=True, timeout=10
        ).stdout


def example(adj_cli_path):
    rules = files("dense_wire_proof").joinpath("dense-rules.adj").read_text(encoding="utf-8")
    payload = {
        "input": "@Ada/V1\n!Ada/V1[sw+example]",
        "target": {"span": [0, 7], "subject_span": [1, 4], "encounter_span": [5, 7]},
        "frames": [{
            "span": [8, 27], "heading_span": [8, 15], "role_span": [8, 9],
            "subject_span": [9, 12], "encounter_span": [13, 15],
            "cells": [{
                "span": [16, 26], "field_span": [16, 18],
                "state_span": [18, 19], "literal_span": [19, 26],
            }],
        }],
        "predictions": [{
            "owner": "symptom", "field": "sweating", "value": "present",
            "cell_span": [16, 26],
        }],
    }
    return run(payload, native_executable=adj_cli_path, execute=offline_cli, rules=rules)
```

The example's `canonical_program` contains one assertion for sweating at
`[16, 26]`. `assertions` adds the exact field, state, literal, and identity
witnesses. `structural_eligible` describes the available wire evidence, and
`rejected_predictions` identifies proposals that failed the evidence join.
The reply also includes `adj_program` and `native_receipt`. Both may contain
source-linked evidence. The application decides where to retain them.

The executor and rule text are application-selected dependencies. The package
uses the executor as its ADJ implementation and checks the returned source
citations. A controlled bundle can pin both dependencies once and expose a
payload-only function to callers.

## Test

Run `sh BUILD` from the package directory for dependency-free unit discovery.
Set `DENSE_WIRE_ADJ_CLI` to the pinned native binary when running the same
command to include integration tests.
