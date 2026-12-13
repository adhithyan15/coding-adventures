# Data-only pilot export judge

`ver35_export_judge.py` composes bounded archive inspection, verified raw Git
object correspondence and the closed codec export checker. The release workflow loads
this entry and its sibling helpers from the separate trusted-main checkout,
using isolated Python. It supplies the expected source revision from GitHub's
commit context and the validated package/version from the tag parser.

Only `code/packages/rust/wasm-leb128` is supported. Unknown profiles refuse
before artifact inspection or Git execution. The entry never invokes Cargo,
evaluates candidate packaging configuration or runs candidate code. Trusted Git
metadata and executable preconditions still apply; a caller-provided hash alone
does not authenticate a release decision.

The expected root comes from the trusted workflow context. Object identity
checks rely on the reader's stated Git/SHA-1 collision assumptions; they do
not authenticate the producer, owner approval or a qualification receipt.

Success emits the artifact SHA-256/length and expected source identity with
`correspondence: matched` and `eligibility: not-evaluated`. This checks a closed
source/export profile, not capability honesty or approval. F13 remains
unavailable. Failures emit fixed refusal text and exit nonzero. There is no
qualification waiver or registry operation.

```bash
python3 -I /trusted/main/code/scripts/ver35_export_judge.py \
  --package code/packages/rust/wasm-leb128 --version 0.2.0 \
  --source-revision EXPECTED_COMMIT --git-dir /trusted/candidate/.git \
  --artifact /trusted/download/wasm-leb128-0.2.0.crate
python3 -m unittest discover -s code/scripts/tests -p test_ver35_export_judge.py
```

The tests use actual harmless Git/archive inputs, drift/refusal controls and
inert import/configuration markers. They check the workflow's trusted entry
path and commit context with standard-library literal layout assertions and
harmless wiring mutations, not a general YAML/shell interpreter. Run the suite
with Python's -S flag to verify its fixture imports without site packages.
Producer/publisher Cargo execution and old/untrusted
workflow versions remain separate boundaries; exact approved-byte upload is
still required before publication can be qualified. See VER35j and #21183.
