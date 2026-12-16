# Changelog: `brick-proofs`

## 0.1.0

- New program (ING05 K3, #21571): `conform`, `conform --chip`, `index`, `gen`, `check`.
- Worked brick `ripple-adder` (`width=4` real, `width=2` twin) with contract, receipt and lock.
- Independence checks (source scan, manifest edges, model file list), the generated indexes and
  their `merge=union` attribute, hostile-input tests for every reader.
- Five planted-defect tests, each with its own named reason.

## 0.1.1 (K3 review round)

Two independent reviews found that `conform` could pass a non-conforming brick.

- **Model files are bound to disk** (`model-files-mismatch`): each listed file must equal
  `brick-models/src/models/<name>` byte for byte; the builder file is scanned for a model
  (`model-in-brick`).
- **A sabotage is rejected only by a counterexample, for every parameter set**; any other error is
  `sabotage-not-run`.
- Minimum obligations from kind and role; an empty or smaller declaration is `obligation-missing`.
- Manifest scan: `package = "..."`, `path = "..."`, dotted and top-level forms, every dependency
  table, path dependencies followed transitively, every `hnl-bricks-*` directory is a builder.
- Source scan: `#[path]`, `include!`, `extern crate`, `mod x;`, glob or aliased `crate`/`super`
  imports are `model-imports-hidden`; byte and C string prefixes are lexed.
- `conform --versions-base-git <ref>` and a BUILD line for the bump rule (pending, with the reason,
  when git cannot say).
- Row 7: the twin is checked by `method enumerated` and `domain full`; a lock row for an unregistered
  brick is `lock-stale`. Row 1 registers every brick together. Row 3: an empty section fails.
- `io::list_files` refuses non-regular entries as documented; `io::list_dirs`; the symlink limit of
  `read_file` is documented.
