# test-bootstrap (OCaml)

The OCaml lane of the Level 0 bootstrap harness ([TF01r](../../../specs/TF01r-ocaml-test-bootstrap.md),
a child of [TF01](../../../specs/TF01-bootstrap-harness.md)), Level 1 matchers (`Expect`), and Level 2
property-based testing engine ([VER05q](../../../specs/VER05q-ocaml-pbt-engine.md), a child of
[VER05](../../../specs/VER05-property-engine.md)).

Provides:
- **Level 0 (`Tfv`, `Verdict`, `Harness`, `Prng.shuffle_order`, `Self_corpus`):** TFV v1 typed AST,
  strict parser, canonical encoder, canonical IEEE-754 float64 bit equality (`Int64.bits_of_float` /
  `Int64.float_of_bits`), closed 15-ID failure vocabulary enforced at the TAP serialization boundary,
  UTF-8 byte-order sorting + SplitMix64 shuffling, exception containment without leaking payloads,
  YAML double-quoted escaping, upfront flushed `1..N` TAP v14 output (`# tf-lane: ocaml`), and the
  standalone 85-case `test-bootstrap-v1` runner (`bin/self_corpus_runner.ml`) with `--seed` and
  `--sabotage always-pass`.
- **Level 1 (`Expect`):** Fluent assertions (`expect`, `not_`, `to_be`, `to_be_f64`, `to_equal`,
  `to_strict_equal`, `to_be_close_to`, `to_contain`, `to_have_length`, `to_throw`, etc.) built on
  TF01 deep equality.
- **Level 2 (`Gen`, `Shrink`, `Budget`, `Runner`, `Corpus`):** SplitMix64 generators, integrated
  shrinking, hierarchical shrink budget (VER05e section 4.1), honest verdicts with CI redaction, and
  the `pbt-v1` conformance evaluator (25/25).

**Zero runtime dependencies beyond the OCaml 5.2 standard library.** Test and dev dependencies are
`alcotest`, `bisect_ppx`, and `ocamlformat`.

## Where it fits

```text
TF01 self-corpus (test-bootstrap-v1, 85 cases) -> L0 Harness & TFV -> L1 Expect matchers
                                                                          |
warrants (VER04) -> generators -> L2 PBT Runner -> verdict (property-counterexample, ...)
                                    |
                                    +-- pbt-v1 corpus (code/specs/fixtures/pbt-v1) pins every lane
```

## Usage

### Level 0 & Level 1

```ocaml
open Coding_adventures_test_bootstrap

let () =
  let suite = Harness.create_suite () in
  Harness.add suite "math/addition" (fun ctx ->
      Expect.(expect 4 |> to_be 4);
      Harness.ctx_deep_equal ctx
        (Tfv.Int (Bigint.of_int (2 + 2)))
        (Tfv.Int (Bigint.of_int 4)));
  Stdlib.exit
    (Harness.run_main suite
       (Array.to_list (Array.sub Sys.argv 1 (Array.length Sys.argv - 1))))
```

### Level 2 (Property-Based Testing)

```ocaml
open Coding_adventures_test_bootstrap

let () =
  let gen = Gen.list ~max_len:20 (Gen.int 0 1000) in
  let sum l = List.fold_left ( + ) 0 l in
  let opts = { Types.default_options with ci = Types.Ci_off } in
  let v = Runner.check ~seed:42L gen opts (fun l -> sum l <= 1000) in
  match v.failure_id with
  | None -> print_endline "held"
  | Some id -> Printf.printf "%s: %s\n" id (Option.value v.message ~default:"")
```

A property is `'a -> bool` and holds iff it returns exactly `true`. Every generator carries a
`canon` (an explicit `Val.t` description), so the engine renders and measures values without
ever applying polymorphic compare, equality or `Obj` to your data. `Gen.map ~canon` and
`Gen.custom ~canon` take your own.

## OCaml specifics (see TF01r and VER05q for the reasoning)

- **Integers & Floats.** SplitMix64 runs on `int64` with unsigned `compare`/`div`/`rem`; TFV and
  fixture integers use hand-written `Bigint.t` (capped at 1,000 digits, no Zarith). IEEE-754
  float64 bit patterns use `int64` via `Int64.bits_of_float` / `Int64.float_of_bits` with
  canonical NaN (`0x7ff8000000000000`) and distinct `-0.0` vs `+0.0`.
- **Exceptions.** Classified by constructor name only (`Printexc.exn_slot_name`); `to_string` is
  never called in L0 or L2 verdicts, so payloads and registered printers never run. `Sys.Break` and
  `Out_of_memory` are never swallowed.
- **Domains.** The L2 budget scope is ambient in `Domain.DLS` (inherited by spawned domains) and can
  be overridden with `?parent`. Counters are shared under one mutex per tree.
- **CI.** `Ci_unset` (the default) redacts like CI. Read the environment yourself with
  `Types.ci_of_env (Sys.getenv_opt "CI")`.

## Tests and build

`BUILD` and `BUILD_windows` declare `# needs-toolchain: python`, verify `test/corpus_data.ml`
against `code/specs/fixtures/pbt-v1/cases.json`, run `dune build @fmt`, build and run
`bin/self_corpus_runner.exe` (85/85), verify `--sabotage always-pass` with
`code/scripts/warrant_negctl.py`, run `code/scripts/bootstrap_harness_conformance.py`, execute all
71 Alcotest suites under `bisect_ppx`, and report per-file coverage via `bisect-ppx-report`.
After editing `pbt-v1/cases.json`, regenerate the embedded module with:

```sh
{ printf 'let json =\n  {pbt|'; cat ../../../specs/fixtures/pbt-v1/cases.json; printf '|pbt}\n'; } > test/corpus_data.ml
```
