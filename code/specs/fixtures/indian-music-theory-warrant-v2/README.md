# indian-music-theory-warrant-v2

Committed `warrant-corpus-v2` corpus for `code/specs/indian-music-theory.warrant` (`IND01` / `VER04r`).

| File | Written by | What it is |
|---|---|---|
| `corpus.json` | `warrant-corpus-gen` | Canonical corpus: types, ops, models, suites, examples, 15 faults and controls, digests |
| `chunks/<claim>.txt` | `warrant-corpus-gen` | One file per suite: chunk lines (`chunks_sha256` in `corpus.json`) |
| `cases.tfv` | `warrant-corpus-gen` | Document `example` rows as a TFV file |
| `corpus.profile` | **author** | Fault list matching `code/packages/rust/indian-music-theory/evidence.bindings` |
| `.gitattributes` | **author** | `* -text` (byte-exact comparison across platforms) |

## Regenerate

```bash
cargo run --release --manifest-path code/packages/rust/Cargo.toml -p coding_adventures_warrant_corpus_gen --bin warrant-corpus-gen -- \
  --warrant code/specs/indian-music-theory.warrant \
  --profile code/specs/fixtures/indian-music-theory-warrant-v2/corpus.profile \
  --bindings code/packages/rust/indian-music-theory/evidence.bindings \
  --out code/specs/fixtures/indian-music-theory-warrant-v2
```

## Verify

```bash
cargo run --release --manifest-path code/packages/rust/Cargo.toml -p coding_adventures_warrant_corpus_gen --bin warrant-corpus-gen -- \
  --check \
  --warrant code/specs/indian-music-theory.warrant \
  --profile code/specs/fixtures/indian-music-theory-warrant-v2/corpus.profile \
  --bindings code/packages/rust/indian-music-theory/evidence.bindings \
  --out code/specs/fixtures/indian-music-theory-warrant-v2

python3 -m coding_adventures_warrant_oracle verify-v2 \
  code/specs/fixtures/indian-music-theory-warrant-v2 \
  --warrant code/specs/indian-music-theory.warrant \
  --profile code/specs/fixtures/indian-music-theory-warrant-v2/corpus.profile \
  --bindings code/packages/rust/indian-music-theory/evidence.bindings \
  --expect-generator warrant-corpus-gen@0.6.0
```
