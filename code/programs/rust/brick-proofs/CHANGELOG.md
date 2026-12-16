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

## 0.1.2 (K3 fix round 2)

A re-review reached `validated` three ways; each is closed and has a test that fails without the fix.

- **`netlist-not-built`**: the claims, every receipt row and every sabotage job must be about the
  module `build(params)` returns (a digest computed by `conform`), and a sabotage claim id must
  name a registered parameter set.
- **`model-in-brick`, now an allow-list**: the builder file may not name `Spec`, `Pred`, `SpecIo`,
  `SpecOut`, `NativeIo`, `NativeOut`, `BvDomain`, nor use macros, `mod`, `extern`, `include*!`,
  `#[path]`; it must name `brick_models::models::<own>`, and `.with_native(` takes a call of an
  imported name.
- **`model-crate-layout`**: `brick-models/src/lib.rs` is an exact fixed text; no `[lib]`, `[[bin]]`,
  `build` or non-path dependency in its manifest; `src/` holds only `lib.rs`, `capabilities.rs`,
  `models/`; `capabilities.rs` is scanned; `models/mod.rs` is index-checked.
- Model files: `macro_rules`, `macro` and `$` are `model-imports-hidden`.
- Manifest walk: backslash, `"""` and `'''` are refused; a missing path-dependency manifest, an
  absolute path, a path outside the packages root and a nested `[workspace]` are errors;
  `workspace = true` resolves against the packages root; the queue is bounded (512 crates).
- `git`: output is capped while reading, the caller's `GIT_DIR` and friends are removed,
  `GIT_CONFIG_NOSYSTEM=1`, `core.fsmonitor=false`; HEAD equal to the base prints
  `pending: base equals head`.
- `--require-versions-base` (pending bump rule becomes `FAIL bump-rule-undecided`); not in BUILD.
- A section of only `-`, `TBD` or `TODO` lines is empty. Hidden-import lookahead is capped.
- `required_capabilities.json` mentions the `git` subprocess. Threat model added to ING05 and the README.
