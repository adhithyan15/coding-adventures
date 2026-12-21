# Bounded MYCIN consultation: local reader, CPU reasoning, immutable replay

This finishes the engineering path over ADJ's existing meningitis and
bloodstream-infection libraries before adding specialty routers or broader
medical coverage. One compact reader proposes byte-grounded interpretations;
an explicit CPU terminology table resolves canonical finding IDs; a deterministic
compiler emits ADJ; the native engine evaluates the saved rulebooks. No second
language model is needed to compile programs or phrase these typed questions.

This is an **unconfirmed research demonstrator**. The clinical clauses and
formularies need independent review. Legacy LR outputs are uncalibrated model
scores, and the dependency correction and dose feasibility model are illustrative.
Native proof verification establishes a computation and its exact archived
statements, not the medical truth of those statements or of an interpretation.

## Run a consultation

From `code/specs/data/medical-shorthand`, use the existing hash-pinned native
binaries and the reader in `evidence/mycin-session-v1/reader`. Creation needs
NumPy; replay needs only Python's standard library and the native binaries.
Do not rebuild binaries underneath saved sessions: their exact identities are
part of the record. A new binary requires a separate source/artifact epoch.

```sh
python -m mycin_session.app \
  --cli ../../../packages/rust/target/debug/adj-lang-cli \
  --verify ../../../packages/rust/target/debug/adj-verify \
  create note.txt /private/fresh-consultation \
  evidence/mycin-session-v1/reader ../mycin-2026 --domain meningitis
```

Choose `--domain bacteremia` for bloodstream source identification. A source
catalog can be installed explicitly with `--catalog source_synth/catalog.json`;
its captured bytes/table are retained in the session CAS and checked in replay.
A source event is at most **128 UTF-8 bytes**, the actual reader context; longer notes
fail instead of being truncated. Add short subsequent notes as separate events.
Automatic long-note segmentation and general medical diagnosis are not included.

`report.json` contains active observations, excluded interpretations, conflicts,
native LR outputs, all grouped questions and treatment abstention/candidate
status. The separate `*.adj`, `*.result.json`, `*.verification.json` and
`*.explanation.txt` files make the native path inspectable. CAS objects retain
original source bytes, raw predictions, terminology normalization, checkpoints,
clinical sources and parent manifests. `manifest.json` seals their identities.

## Follow up and correct

Choose a question ID from the immediate parent's report, put an allowed value
in `answer.txt`, and append an immutable child. Answer text is kept exactly as
provided. A typed enum, `unknown`, or `unavailable` needs **zero model calls**.
Other prose is read locally, retaining the original question context.

```sh
python -m mycin_session.app --cli /path/to/adj-lang-cli --verify /path/to/adj-verify \
  add /private/parent answer.txt /private/fresh-child --question-id QUESTION_ID
```

Known fields are not asked again. `unavailable` suppresses repeat questioning;
`unknown` remains unresolved. Neither creates a negative observation. A stated
negative laboratory result is different from denial of a positive assertion.
Family/history, uncertainty and questions do not enter current patient facts.
Conflicting values are withheld together. Add `--replace` to explicitly resolve
a recorded field question; an unrelated, uncertain, or wrong-scope replacement
is rejected before old evidence is retired. All prior source events remain.

Question ranking runs each possible result in a separate native program. It
measures changes in this model's leader/margin; it is **not** calibrated expected
information gain, a test-order recommendation, or evidence that an answer is true.

## Coverage constraints and context

Treatment output is withheld without an explicit complete therapy profile.
`--profile profile.json` accepts exactly these fields:

```json
{"age_band":"adult","exclusions_complete":true,"exclusions":[],
 "risks_complete":true,"risks":[],"resistance_complete":true,"resistance":[]}
```

Those empty lists are explicit caller assertions, never defaults. Only the
captured formulary's modeled exclusions, risk names and resistance edges are
accepted; unmodeled context is rejected. Pediatric scope, conflicting age,
uninterpreted text, unresolved relevant uncertainty, prior-only organism scores,
or an unmapped significant organism block candidate coverage. This finite
profile is a mechanism demonstration, not a complete clinical history.

The native integer solver selects draft coverage under combination, exclusion,
resistance and illustrative dose-window constraints. Meningitis uses the
existing **gated** formulary's accepted edges, preserving its removal of a
single-agent coverage claim from the original draft. Both originals and the
transformation are retained. Bloodstream dosing is explicitly unmodeled.
Outputs are labeled unconfirmed candidates and never prescriptions. Optimization
is replayed; independent optimality and medical-safety certificates are not claimed.

## Replay and software updates

```sh
python offline.py python -m mycin_session.app \
  --cli /path/to/adj-lang-cli --verify /path/to/adj-verify replay /private/session
python -m mycin_session.app --cli /path/to/adj-lang-cli --verify /path/to/adj-verify \
  revise /private/session /private/fresh-revision baseline
```

Use `dependency-corrected` to restore the existing M8 illustrative interaction.
Revisions reuse interpretations at zero model calls. Parent manifests and files
are archived in each child; replay checks unchanged history/configuration and
that contextual answers really correspond to their immediate parent's question.
It rebuilds captured clinical imports, terminology normalization, projection,
programs and native outputs. The original neural inference is **not re-proved**;
its saved frames, reader identity and exact evidence are inspectable.

Linux `offline.py` denies socket syscalls and descendants inherit the filter.
This is measured network denial for replay, not complete OS confinement or
proof of regulatory compliance. Native execution uses the existing hard-limit
Runner; a consultation additionally caps 128 programs, 256 KiB per program,
4 MiB total program bytes and 64 MiB native artifacts. Files/import graphs,
events and lineage also have explicit bounds. Unsupported hosts fail closed.

## Train and reproduce the demonstration

```sh
python -m mycin_session.data /private/fresh-data --count 30000 --eval-count 256
JAX_PLATFORMS=cpu OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=4 \
  python -m synthetic_reader.train /private/fresh-data /private/fresh-model \
  --allow-assistant-synthetic --steps 2000 --batch-size 16 --checkpoint-every 500 \
  --initial-student evidence/synthetic-bootstrap-v1/demo-reader
python -m mycin_session.showcase /private/fresh-model/student /private/fresh-demo \
  ../mycin-2026 /path/to/adj-lang-cli /path/to/adj-verify
python -m unittest mycin_session.test_domain mycin_session.test_engine mycin_session.test_native
```

The catalog contains 58 finding/answer concepts, 16 rendering families and
explicit state/scope/time labels. It produces assistant-authored synthetic
supervision, not physician-reviewed gold. The recorded run's exact parent,
corpus, code epochs, checkpoints and scores are in
[`evidence/mycin-session-v1`](../evidence/mycin-session-v1/README.md).
Holdouts separate realization families but share vocabulary/components; they
do not establish clinical generalization or frontier-model parity.

`domain.py`, `knowledge.py`, `therapy.py` and `engine.py` are pure consumers of
injected bytes/assets/callbacks. `app.py`, `data.py`, `build_catalog.py` and
`showcase.py` are explicit host boundaries. See `required_capabilities.json`.
Generated scoped capability interfaces and complete transitive/native-effect
analysis remain gaps; private paths and hashes are not OS sandboxing.

The optional research flag `--reader-mode clause_refine` rereads each predicted
clause with the same CAS reader, retaining first-pass/candidate evidence and
actual 1+N forward-pass counts. Only a single full-slice candidate can replace
attributes. Global context outside a slice may be lost. Mode and intermediate
assets are immutable across a consultation's lineage; CPU replay checks their
assembly without model calls. See `source_synth/README.md` and its explicitly
development-only pilot; single-pass remains the default.
