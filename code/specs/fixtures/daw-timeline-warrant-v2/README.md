# daw-timeline-warrant-v2

The committed `warrant-corpus-v2` corpus of `code/specs/daw-timeline.warrant` (`DAW04`, `VER04r`).

| File | Written by | What it is |
|---|---|---|
| `corpus.json` | `warrant-corpus-gen` | the canonical corpus: types, ops, models, 14 suites (774,234 cases), 23 examples, 16 faults and controls, digests |
| `chunks/<claim>.txt` | `warrant-corpus-gen` | one file per suite (14): the chunk lines (`chunks_sha256` in `corpus.json` is the SHA-256 of the file) |
| `cases.tfv` | `warrant-corpus-gen` | the document's 23 `example` rows as a TFV file |
| `corpus.profile` | **a person** | the 16 fault lines matching `code/packages/rust/daw-timeline/evidence.bindings` |
| `.gitattributes` | a person | `* -text`: git must not normalize or re-encode bytes in this directory |

## Regenerate

From the repository root. Never edit `corpus.json`, `cases.tfv` or `chunks/` by hand.

```bash
cargo run --release --manifest-path code/packages/rust/Cargo.toml -p coding_adventures_warrant_corpus_gen --bin warrant-corpus-gen -- \
  --warrant code/specs/daw-timeline.warrant \
  --profile code/specs/fixtures/daw-timeline-warrant-v2/corpus.profile \
  --bindings code/packages/rust/daw-timeline/evidence.bindings \
  --out code/specs/fixtures/daw-timeline-warrant-v2
```

## What checks it

- **`rust/warrant-corpus-gen`**: runs the command above with `--check` and compares `corpus.json`, `cases.tfv`, and `chunks/` byte for byte.
- **`python/warrant-oracle`**: runs `verify-v2 code/specs/fixtures/daw-timeline-warrant-v2 --warrant code/specs/daw-timeline.warrant --profile code/specs/fixtures/daw-timeline-warrant-v2/corpus.profile --bindings code/packages/rust/daw-timeline/evidence.bindings --expect-generator warrant-corpus-gen@0.6.0`.

Both checks are wired into `code/programs/go/build-tool/repository_inputs.go` via `warrantAdopters`, `warrantOraclePaths`, and `warrantEvidenceRow("daw-timeline")`.

## Hashes

`corpus.json` SHA-256 `fccadc13e2e24be876045a46fd942e47e031a4258557dd3ee67f35631020b147`,
`cases.tfv` SHA-256 `8b145ca4232fe6dcc3bfe9e9f739ddc6fbd32457df3607b0dc2b7ee5c2813256`,
`profile_sha256` `19ea45d1112a9820dae4450ffeb8f09bd5dd14049520cce0536c4f75907e10bb`.
