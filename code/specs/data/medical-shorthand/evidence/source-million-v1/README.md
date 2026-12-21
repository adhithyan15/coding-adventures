# Source-informed million-note corpus and CPU adaptation

The corpus is complete; the longer CPU adaptation is in progress at this
publication stage. `RUN.json` records that stage explicitly. No final reader
accuracy is claimed before checkpoint selection and final evaluation finish.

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

The configured update runs **12,000 CPU steps at batch 32**, with checkpoints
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
tests passed**. The old reader passed 7/8 newly fixed development controls;
`parent-development-controls.json` retains all predictions, not only successes.
The structural/data controls establish internal consistency, not medical truth.

See [reproduction commands](../../source_synth/README.md), the
[bounded MYCIN consultation](../../mycin_session/README.md), and the
[prospective clinical study protocol](../../PAPER_PROTOCOL.md).
