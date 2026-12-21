# Source-informed million-note corpus and CPU adaptation

The corpus, CPU adaptation, held-out evaluation and native/offline replay are
complete. `RUN.json` preserves the earlier in-progress publication stage;
`RUN_COMPLETE.json` records completion without rewriting that history.

## Measured reader results

The unchanged **233,875-parameter** byte reader has **944,596 bytes of weights**.
The run completed 12,000 CPU updates at batch 32 in **85m14.506s** including
cache preparation and evaluation, with **2,829,193,216 bytes peak RSS**. The
development-selected checkpoint was step 12,000, threshold 0.0; both that
checkpoint and the full run saw **384,000 distinct training notes**.

Strict joint F1 requires the exact span and all seven attributes to match.
Exact-note accuracy requires the entire frame set to match. On 2,048 held-out
synthetic notes containing 3,602 intended frames:

| System | Joint F1 | Exact-note accuracy |
|---|---:|---:|
| Parent reader, raw | 16.65% | 6.30% |
| Parent plus CPU terminology grounding | 43.62% | 18.60% |
| New reader, raw | 79.65% | 67.58% |
| New reader plus CPU terminology grounding | **91.42%** | **84.96%** |
| Optional clause rereading, raw | 80.65% | 69.29% |
| Optional clause rereading plus grounding | 92.56% | 86.62% |

Random initialization scored zero joint F1. Development raw F1 was 91.84%,
substantially higher than raw test F1: held-out forms still expose canonical
value and state errors. CPU grounding resolves quoted aliases using the captured
table; it does not establish medical truth. Full raw, grounded and optional
predictions, including failures, are retained here. Every returned span was
byte-valid; byte validity alone does not establish correct interpretation.

Clause rereading was designed using a development pilot, remains optional and
did not participate in primary checkpoint selection. It used **5,620 forward
passes versus 2,048** and made 64 previously incorrect grounded notes exact
while making **30 previously exact notes incorrect**. Do not treat it as an
unqualified reliability improvement. `validation/error-analysis.json` reproduces
all scores and retains the first fifteen primary grounded failures. Remaining
matched-span errors include kind/certainty, polarity, subject and time; its
attribute counts overlap and must not be added as independent frame errors.

A fresh NumPy process, with no JAX loaded, measured extraction plus grounding
on eight fixed development notes repeated 30 times: **23.68 ms p50 / 29.36 ms
p95**, **35,942,400 bytes peak RSS**. Optional rereading measured 41.40 / 64.34 ms.
These are warm-parameter reader timings on a shared Linux Xeon host with four
CPU equivalents, recorded while optional evaluation was also running. They
exclude native reasoning and are not isolated deployment or Mac benchmarks.

## End-to-end evidence

Both inference modes matched all eight new active-observation controls. The
single-pass reader matched all five existing meningitis, bacteremia, scope,
conflict and dependency development controls. These checks compare observation
projection, not full semantic parses or independent clinical outcomes.

`native/` contains actual reader-to-CAS-to-ADJ executions, follow-up questions,
draft candidate/withheld outputs, typed follow-up and a rule revision. Typed
follow-up and rule revision used **zero new model calls**. The two new source
controls executed 45 and 47 native programs, respectively. Socket-denied cold
replay checked 47 programs for the clause-refined conflict case and 37 for the
rule-revision lineage, with zero model calls and no neural runtime loaded.
`validation/extracted-replay.json` additionally records successful cold replay
from a fresh private ZIP extraction against all 74 captured runtime file pins.

Use `frozen-runtime/` for these cases. Git checkouts do not preserve private
directory permissions: copy cases into an owned private directory and set CAS
and CAS object directories to 0700 before replay, or extract the supplied ZIP
with `umask 077`. The exact two Linux binary hashes in each manifest are
required; binaries are not bundled. Different builds or Macs need fresh case
epochs. From the frozen runtime, replay an absolute private case path with:

```sh
python3 offline.py python3 -m mycin_session.app \
  --cli /path/to/adj-lang-cli --verify /path/to/adj-verify replay /private/case
```

`producers/` retains the original local artifact applications, including their
run-specific workspace paths. Portable generation/training commands are in the
source pipeline README and training kit. The full corpus and CPU training kit
are external ZIPs identified by size/hash in `RUN_COMPLETE.json`; the kit includes
the original parent checkpoint, selected reader, frozen runtime and source
licenses. The million shards are reproducible and are not duplicated in Git.

## Captured corpus

- **1,000,000 training**, **2,048 development**, **2,048 test** notes, in 22
  compressed shards. All 1,004,096 normalized notes are distinct.
- **1,174,975 distinct clause texts**, with consistent intended meanings and no
  exact normalized clause crossing partitions.
- **140,446 retained paired contrast cases**, changing subject/time/polarity;
  234,929 legacy-rehearsal and 769,167 source-grammar notes overall.
- **1,931,749 intended frames**, each with exact UTF-8 byte boundaries. These
  are assistant-authored unreviewed labels, not physician-adjudicated gold.
- **111,303,356 compressed bytes**, **1,157,435,413 uncompressed JSONL bytes**;
  generation completed in **5m19.398s** on this host.

`corpus-manifest.json` seals every shard hash/count/byte budget, source/catalog
identities, generation code, accepted-state counts and training-only schema.
`*-sample.jsonl` previews are not replacements for the complete training set.
The full downloadable corpus is supplied separately in this chat's workspace.

The [source survey](../../source_synth/SOURCES.md) distinguishes actual use and
access/license exclusions. The source bank contains MIT medspaCy cues, Apache
Synthea formatting code and twelve CC BY previously exposed TRAIN reports,
with 35 exact observed wording anchors. Sources inform linguistic forms, not
the truth of invented clinical findings. MIMIC and full RxNorm are not imported.
Attribution, license files and the upstream Synthea NOTICE accompany the corpus.

## Experiment boundary

Generation/source implementation was committed in `72343a4e61`, after the spec
in `df6656cab1`. All source snapshots and original reader/runtime epochs remain
available. The baseline is the 233,875-parameter MYCIN reader with weights
`f28210d3dc3aad48bc82eeb6697c964618c1888c566de9ca967ce098375c4408`.

The update ran **12,000 CPU steps at batch 32**, with checkpoints
every 2,000 steps. That is 384,000 distinct examples in the first permutation,
not an assertion that the whole million was trained. A signed-int16 disk cache
regenerates all notes and rechecks global uniqueness before numerical updates.
Development chooses checkpoint/threshold; raw/grounded test scores, parent and
random baselines and every failure are retained after selection.

Layout families and sorted deduplicated semantic-case signatures are partitioned
before generation. Vocabulary/cue components are shared; warm-start exposure to
earlier corpora remains. These controls do not constitute a clinical blind test
or a frontier-model comparison. The existing clinical rulebooks are still
unconfirmed and their LR outputs uncalibrated; dose feasibility is illustrative.

Before the long run, **105 structural, gradient, native/offline and regression
tests passed**. After optional inference wiring, **18 affected tests** passed,
including native/offline replay; the new pure refiner has 100% statement coverage.
The dedicated GitHub job at implementation head `51c13074fe` also passed with
a fresh native build and CPU gradient test. The old reader passed 7/8 newly fixed
active-observation controls;
`parent-development-controls.json` retains all predictions, not only successes.
The structural/data controls establish internal consistency, not medical truth.

See [reproduction commands](../../source_synth/README.md), the
[bounded MYCIN consultation](../../mycin_session/README.md), and the
[prospective clinical study protocol](../../PAPER_PROTOCOL.md).
