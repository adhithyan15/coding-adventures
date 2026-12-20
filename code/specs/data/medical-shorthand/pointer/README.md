# Local byte-pointer student and installed knowledge assets

This is a research executable for the architecture in
[ADJ-BYTE-POINTER-STUDENT.md](../../../../ADJ-BYTE-POINTER-STUDENT.md).
It separates reading, typed compilation, installed knowledge, CPU execution,
and replay. It does not establish clinical accuracy or a general diagnostic
system. Medical specialties are schema/rulebook assets; the runtime has no
specialty-specific evaluator branches.

```mermaid
flowchart LR
  B[Original UTF-8 bytes] --> M[Compact local byte encoder]
  M --> P[BIO pointers and factorized semantic heads]
  P --> I[Validated interpretation and explicit gaps]
  I --> C[Deterministic typed ADJ compiler]
  A[Versioned rulebook assets in local CAS] --> C
  C --> R[Compiled ADJ executable on CPU]
  R --> T[Result, proof, review requirements and replay record]
```

The student predicts evidence boundaries and seven separate semantic attributes.
Quotes are slices of input bytes by construction. UTF-8-aware decoding prevents
partial characters. Invalid combinations are withheld and remain uncovered.
Its first version has non-overlapping evidence frames, a bounded context, and a
schema learned from training records. New domains need suitable supervision;
changing a schema does not confer zero-shot understanding. Open numeric values,
units, nested frames and unrestricted computations need further typed extensions.

## Install and collect an exploratory source bank

Run these commands from `code/specs/data/medical-shorthand`. Training uses JAX;
CPU deployment uses NumPy; ADJ replay imports neither. Install dependencies in
an isolated environment with [requirements-train.txt](requirements-train.txt).
Supply the exact pinned Phi-4-mini weights from the parent teacher registry.

```sh
python -m pointer.collect /private/bank /models/Phi-4-mini-instruct-Q4_K_M.gguf --count 256 --threads 4
python -m pointer.shards /private/bank /private/dataset --count 1000000 --eval-count 128 --allow-silver
JAX_PLATFORMS=cpu OPENBLAS_NUM_THREADS=1 python -m pointer.experiment /private/bank /private/student --steps 1000 --train-examples 1000000 --allow-silver
```

These counts configure a run, not a claim that one million examples were produced
or validated. The collector preserves raw completions and rejects obvious
concept/polarity/time/experiencer mismatches. Its accepted labels remain
**exploratory silver**, requiring an explicit opt-in for training. The existing
human-reviewed export gate is unchanged. The assistant-authored unit-test strings
are test-only and never enter the source bank.

Source families receive splits before composition. Case/whitespace variation and
composition introduce no new prose. Every row retains source IDs. Disk-backed
deduplication rejects cross-split collisions and refuses to inflate counts with
duplicates. Sharding resumes by checking original deterministic compositions.
Training creates one batch at a time from a virtual dataset, so a million-example
configuration does not require a million-example array in RAM. Distinct source
families and rejection rates matter more than composition counts.

## Draft, install and test a rulebook

```sh
python -m pointer.prepare_demo /private/author-input ../mycin-2026/treatment/antibiotics/dose_caps.adj
python -m pointer.author /private/draft /private/cas /private/author-input/source.txt /private/author-input/interface.json /private/author-input/tests.json /models/Phi-4-mini-instruct-Q4_K_M.gguf /bin/adj-lang-cli /bin/adj-verify
```

The local model proposes typed positive-Datalog rules and exact source warrants.
It cannot emit host commands or arbitrary executable ADJ strings. The compiler
checks declared signatures, vocabulary, variable binding, bounded syntax and
quote occurrences. Caller-supplied tests exercise the candidate independently;
the model does not write those tests. All packages stay marked `candidate`.
Clinical approval, authenticated publication, source currency, applicability
assessment and guideline conflict resolution are not supplied by literal proof
verification or these structural tests.

Installed source, typed specification, compiled ADJ, producer and tests are
content addressed. Package-local predicate namespaces prevent accidental joins
between specialties. Multiple installed packages can consume the same finding
interface. Cross-package derived-relation composition needs an explicit future
interface; name/arity agreement alone is insufficient.

## Read, execute, replay and correct

```sh
OPENBLAS_NUM_THREADS=1 python -m pointer.cli case /private/cas /private/case --note /private/note.txt --student /private/student --asset ASSET_DIGEST --allow-candidate --cli /bin/adj-lang-cli --verify /bin/adj-verify
python -m pointer.cli replay /private/cas /private/case --cli /bin/adj-lang-cli --verify /bin/adj-verify
python -m pointer.cli revise /private/cas /private/corrected --original /private/case --completion /private/corrected-interpretation.json --reason 'Reviewed case correction' --cli /bin/adj-lang-cli --verify /bin/adj-verify
```

`--completion` can also supply the parent extractor's output contract in place of
student inference. A second learned planner is optional; direct facts and queries
already compile deterministically. Cases retain compiler pairs for inspection,
marked ineligible for automatic training export. No second neural model is
claimed to have been trained here.

A revision creates a new record linked to its predecessor. `revise --asset DIGEST`
reasons over a new rulebook using the old recorded interpretation, with no model
call. Old cases keep their exact rulebook pins and remain replayable. Shared
objects are verified on read, and missing offline assets fail. Contradictions,
uncertainties, unsupported vocabulary and gaps are explicit review requirements;
no derived constraint is a certificate of prescribing safety. Automatic
cross-case invalidation, correction-radius measurements, and regression training
from human corrections remain separate experiments.

## Validation

```sh
python -m unittest pointer.test_contract pointer.test_assets pointer.test_shards
JAX_PLATFORMS=cpu OPENBLAS_NUM_THREADS=1 python -m unittest pointer.test_network
```

Native integration tests require built `adj-lang-cli` and `adj-verify` executables
in the Rust debug target. Core quotation/derivation verification is separate from
semantic extraction correctness and clinical validity. Numerical training replay
across different hardware/backends is not claimed; decision replay avoids model
inference altogether.
