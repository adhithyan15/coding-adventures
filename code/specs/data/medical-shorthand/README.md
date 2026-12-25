# Medical shorthand → grounded ADJ → CPU reasoning and replay

This experimental application connects a **local language model** to the existing
ADJ compiler, engine, explanation renderer and byte-citation verifier. Python
validates and emits data; ADJ evaluates the rules. See the
[specification](../../ADJ-MEDICAL-SHORTHAND.md).

The bounded [MYCIN consultation](mycin_session/README.md) connects the compact
reader to existing meningitis and bloodstream-infection rulebooks, grouped CPU
follow-up questions, candidate coverage constraints and immutable offline replay.
It is an unconfirmed research workflow; its clinical rules need review.

The [saved v2 showcase](evidence/showcase-v2/README.md) presents actual shorthand
extraction, byte evidence, emitted ADJ, CPU questions, a supplied answer, a CAS
rule update and five cold replays. Its downloadable standalone viewer needs no
model or server; the presenter guide includes real local rerun commands.

The [first technical report](paper/README.md), v0.1, authored by Adhithya
Rajasekaran as an independent researcher, records measured CPU results and the
proposed GPU-free, data-local specialist architecture. It separates future
private adaptation/PII-aware learning from demonstrated capabilities.

Numerical reader/training dependencies stay in an explicitly selected local
research environment. Standard CI installs no numerical Python packages and
checks stdlib contracts plus native fixture replay. The complete numerical
suite remains available as [local qualification](LOCAL_QUALIFICATION.md);
passing the standard subset does not qualify model inference or training.

The [source-informed synthetic pipeline](source_synth/README.md) adds licensed
context/format sources, million-note compressed shards and CPU adaptation with
bounded disk-backed batches. Its intended labels remain assistant-authored and
unreviewed; raw and CPU-grounded test results are reported separately.

The [full-corpus curriculum](source_curriculum/README.md) adds 100,000 targeted
notes and requires complete coverage of the original million and all targets
before a checkpoint is eligible for selection. It preserves exact numeric
optimizer continuation and separate fresh/exposed-test comparisons. The
[completed evidence](evidence/full-million-curriculum-v1/README.md) records all
37,500 CPU updates, full coverage, fresh synthetic gains and substantial
remaining layout regressions; its [review guide](evidence/full-million-curriculum-v1/REVIEW_GUIDE.md)
explains the extraction, rulebook and replay boundaries.

The [layout-repair follow-up](layout_repair/README.md) targets the measured
metadata segmentation and scope/time weaknesses while preserving v1 evidence.
It adds independently checked synthetic clauses, exact target TRAIN rehearsal,
fresh stratified holdouts and explicitly exposed old regression endpoints.
Its [completed v2 evidence](evidence/layout-repair-v2/README.md) records 43,750
CPU updates, 200,000 new repair notes, complete 1.3-million-example coverage,
matched-threshold layout repair, fresh synthetic results and raw-reader
regressions alongside actual offline inference and zero-model replay.

The first case preserves a complaint, explicit denial, possible condition,
question and family history. CPU rules derive clarification needs and leave a
diagnosis query unresolved when only uncertain evidence exists. These are
workflow rules, not diagnostic/treatment recommendations.
The first measured local run and its actual ADJ/proof artifacts are in
[RESULTS.md](RESULTS.md).
The [paper protocol](PAPER_PROTOCOL.md) specifies the proposed bounded medical
screening study, frontier comparisons, shared rulebook CAS and measured
correction locality, explicitly separating them from the current demo.

The [model-knowledge authoring path](model_knowledge/README.md) provides twelve
actual assistant-authored antibiotic review proposals with inferred provenance,
executable CPU controls and doctor-facing rule cards. This is separate from
collecting reader-training annotations.

The [synthetic bootstrap](synthetic_reader/README.md) is the explicitly
authorized assistant-authored reader-training path: messy notes and intended
interpretations generated together, actual compact CPU training, synthetic
realization-family holdouts and native execution/replay of actual predictions.
It requires no physician labeling. Its unreviewed synthetic tier is separate
from historical test-only sources and human-adjudicated clinical exports.

The original live producer is the pinned **Phi-4-mini 3.8B teacher**. That run proves
local integration, not a newly trained tiny model or broad medical accuracy.
The [pointer extension](pointer/README.md) supplies actual compact-reader training,
shared CAS rulebooks and negative generalization results. The
[clinical review packet](clinical_review/README.md) prepares twelve previously
exposed public train articles for independent real-text annotation; it supplies
no model labels and preserves original holdouts. Test-only fixtures cannot be
exported as training data.

The [trained synthetic bootstrap and replay packet](evidence/synthetic-bootstrap-v1/HANDOFF.md)
now supplies 100,000 actual synthetic training notes, a 228,152-parameter CPU
reader, optional CPU alias grounding, measured raw/hybrid results and a working
six-case medication-review demonstrator. Its labels are assistant-authored;
no physician labeling was required. Synthetic evaluation is not clinical accuracy.

## Build and verify

From the repository root:

```sh
cargo build --locked --manifest-path code/packages/rust/Cargo.toml \
  -p adj-lang-cli --bin adj-lang-cli --bin adj-verify
cd code/specs/data/medical-shorthand
python3 -m unittest -q test_medical_adj
```

Orchestration and replay use the Python standard library. Native integration
tests require the built binaries; they never silently skip missing tools.
`--cli` and `--verify` before the subcommand select other local executables.
The pure contract/model-adapter tests are also registered in portfolio CI via
`code/scripts/check_medical_shorthand.py`; that lightweight selection does not
claim to run the separate native integration suite.

```sh
# Explicit infrastructure fixture: no model loaded or called.
python3 demo.py fixture --out /path/to/private-output/fixture
python3 demo.py replay /path/to/private-output/fixture
```

## Live local extraction

Install `llama-cpp-python==0.3.16` in a separate virtual environment and provide
the weights from [ADJ105's pinned model manifest](../adj105-chest-pain-head-to-head/training/MODELS.md).
The adapter's [declarative pins](teacher_pins.json) reproduce
[ADJ106's exact teacher identities](../adj106-pv-causality/training/llm_synth/llm.py)
without importing that script. It verifies the weight bytes before loading. Teacher B is MIT-licensed
`Phi-4-mini-instruct-Q4_K_M.gguf`, SHA-256
`88c00229914083cd112853aab84ed51b87bdf6b9ce42f532d8c85c7c63b1730a`.
Teacher A is the existing Apache-2.0 Qwen3-8B pin.

```sh
/path/to/model-venv/bin/python demo.py extract \
  --input /path/to/note.txt --teacher B --threads 4 \
  --weights /path/to/Phi-4-mini-instruct-Q4_K_M.gguf \
  --out /path/to/private-output/live
python3 demo.py replay /path/to/private-output/live
```

Notes are UTF-8 and at most 4,096 bytes in the first local adapter. The versioned
prompt contains a small explicit abbreviation glossary. Constrained decoding
binds kind/certainty, and code computes exact byte offsets. Ambiguous repeated
quotes require an explicit occurrence in the core contract; the first model
adapter requests unique complete clauses. Up to three attempts may use
validation feedback, and all attempts are recorded. Outputs are not repaired
by hand. A `.attempt.json` sidecar preserves unsuccessful raw extractions.
All files are created exclusively and private; select a new output for retry.

On a runtime built for Apple Metal, `--gpu-layers -1` allows local teacher
offload. ADJ reasoning remains on CPU. CPU-only model inference is the default.
Mac performance and training have not been measured here. There is no model
download, HTTP endpoint or remote fallback in the inference path.

## Replay records

Each bundle holds original `source.bin`, `completion.json`, `producer.json`,
`interpretation.json`, grounded `program.adj`, `policy.txt`, content-addressed
`snapshots/`, native `result.json`, `verification.json`, `explanation.txt`, and
a `manifest.json` pinning content, implementation and executables.

Model interpretations carry inferred trust. Copying bytes does not establish
semantic correctness. Questions are recorded and queried, never asserted as
answers. Current questions cannot match historical findings. Missing meaningful
text remains explicit and drives review. Unspecified-time questions allow any
time deliberately.
The v2 contract gives questions unknown polarity and retrieves the explicit
polarity of a supported finding. It does not yet represent arbitrary why/how
or compound questions. Earlier v1 runs exposed question-polarity confusion and
remain diagnostic records requiring their original software, not v2 bundles.

Replay checks pins, rebuilds ADJ from the recorded interpretation, runs the
selected CPU binaries and compares all three output artifacts byte for byte.
It never imports the model adapter or calls inference. It needs the recorded
implementation and executable versions; intentional changes require a new
bundle or the original versions. Hashes detect drift relative to a manifest;
unsigned records do not prove authorship or prevent wholesale replacement.

## Synthetic pilot

```sh
python3 synth.py specs --seed 117 --count 3
/path/to/model-venv/bin/python synth.py run \
  --seed 117 --count 3 --teacher B --threads 4 \
  --weights /path/to/Phi-4-mini-instruct-Q4_K_M.gguf \
  --out /path/to/private-output/pilot
# Repeat exactly the same configuration with --resume after interruption.
```

A local teacher renders the structured specification. A separate extraction
call sees only the resulting note, without that specification. The pipeline
checks bytes, compilation, CPU proofs and equality with intended semantic items.
Raw outputs and rejections are retained. Case directories are atomically
published; resume checks their integrity and refuses changed configuration.
An advisory lock prevents simultaneous writers. Count is part of configuration.

The starter catalogue has six symptoms, six conditions, three subjects and
three styles. It demonstrates the machinery, not all medicine. The same semantic
scenario always stays in one split, even across seeds. A broader licensed
catalogue and real-text evaluation are later training milestones. No
assistant-authored training narrative is generated by these scripts.

Passing records are **candidates needing human review**. A reviewer checks
semantic entailment, scope, questions, omissions and extra assertions. Review
entries name the exact SHA-256 of `record.json`:

```json
[{"candidate_sha256":"<digest>","approved":true,"review_kind":"human","reviewer":"<identity>"}]
```

```sh
python3 synth.py export /path/to/private-output/pilot \
  --reviews /path/to/reviews.json --out /path/to/private-output/training
```

Export writes hashed JSONL shards. `target` is the student's extraction contract;
`adj_program` is the CPU validation artifact. A sampled specification or model
agreement is not human-reviewed gold. Export independently reconstructs the
scenario/split from the pinned run, refusing dev/test records and fixture
producers. Review identities are attestations, not authenticated signatures.

## Offline checks and scope

On Linux with libseccomp:

```sh
python3 offline.py -- python3 demo.py replay /path/to/private-output/live
```

The harness denies socket syscalls and closes inherited non-stdio descriptors.
It can also run extraction/generation against installed weights. Socket creation
must fail in the negative control, while replay succeeds. This is a narrow
Linux offline test, not a filesystem sandbox or Mac deployment certification.

`core.py` is pure. Host adapters bind selected local executables, weights and
output directories. Complete transitive native capability analysis, generated
Python capability interfaces and OS filesystem confinement are not implemented.
Keep notes, completions, caches and bundles in private local storage.

Historical runtime trees are stored as verified archives; see [EVIDENCE_STORAGE.md](EVIDENCE_STORAGE.md) for exact materialization before historical continuation.
