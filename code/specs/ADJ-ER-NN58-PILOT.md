# ADJ synthetic ED intake pilot with NN58

## Scope

Compare conditional reader paging with four always-on readers on one synthetic emergency department intake note at a time. The router emits reader names. Each reader emits findings with original UTF-8 byte spans. The native Rust ADJ interpreter evaluates the research rules and returns proof citations. The study measures agreement with synthetic gold annotations and does not evaluate clinical decision quality.

## Evidence and replay

Each finding has one of ten field names, a normalized value and a half-open byte interval into the selected source. Serialize facts, the frozen rulebook and the queries as a standalone ADJ program. Keep the original UTF-8 source bytes, SHA-256 digests and exact span references beside the program. A saved program replays with the native interpreter and no model files. Sensitivity trials mark a hypothetical replacement as a separate source and leave the original program intact.

Use distinct local source names within each case, with case-insensitive uniqueness and reserved output-name checks. Preserve each accepted source spelling in the evidence and proof. Add counterfactual and amendment filenames to the reserved names of the operations that create them. Reject case-insensitive duplicate episode IDs before creating case directories. In the standalone export, validate that the input, output report and generated evidence paths are distinct before opening the report, including existing aliases of the same file.

## Benchmark contract

Generate disjoint TRAIN, DEV and TEST wording catalogs of 48,000, 4,000 and 8,000 records. Fit byte n-gram statistics on TRAIN and use the pinned NN58 scalar interpreter for every affine gradient and optimizer update. Select routing and reader thresholds on DEV. Report expert calls, finding recall, exact value-and-span sets, and exact hypothesis, uncertainty and follow-up sets. Evaluate ADJ outputs against the frozen rules supplied with gold findings. Keep source-level citation checks separate from memoized comparisons of semantic label sets.

Validate proof behavior against the independent rule oracle. Report false and missed findings alongside successful demos. Freeze novel combinations and temporal controls before candidate scoring.

## Selective reader comparison

The baseline can emit several competing labels for one fragment. The selective reader uses the same NN58 pages. Fit monotone score reliability tables for each finding label on DEV. Choose a minimum reliability and winner margin that minimize extra findings while retaining at least 90% of exact baseline DEV findings. Emit the winning finding or abstain. Retain only scalar scores across page loads. The method assumes one gold finding per fragment and preserves the router, source offsets, and ADJ rules.

Freeze the calibration selection before scoring TEST. Compare both decoders under learned and always-all routing. Report finding recall, extra findings and whole-program agreement. Reliability values describe DEV examples and carry no clinical interpretation.

## Independently frozen challenge and corrections

Freeze the digest of the separate authored challenge before evaluating either reader. Compare the locked readers on unseen co-occurrences, negation, attribution, contradictions and distractor-only encounters. Keep the authored challenge data with the local release candidate.

For temporal controls, store the original findings from each source. A typed correction annotation names an earlier finding of the same field and its replacement. ADJ derives which reports are superseded before applying the ED rules to active findings. Validation rejects backwards links, unknown references, cross-field links and duplicate source names. Separate proof queries cite the correction annotation and both original observations. The temporal probe replays supplied observations without predicting chronology from the note.

## DEV-error-driven training

The first selective pass suppresses spurious findings and misses many findings with novel symptom wording, negation, and uncertainty. Preserve the 48,000-row original TRAIN layout and add a separate 36,000-note training curriculum for those DEV failures. Include matched positive, negative, and uncertain statements, contextual lookalikes without current-patient annotations, and mixed cues. Verify all added gold byte spans and check for exact phrase overlap against frozen evaluation splits.

Keep the same architecture and per-head VM update budget. Refit the byte-feature statistics and all NN58 heads, then recalibrate on the original DEV. Record the overlay digest before scoring. The original TEST and first challenge are reused diagnostics. Freeze a new, independently authored audit set before candidate scoring and report both missed and extra findings.

## Local release record

Prepare local model and dataset repository layouts and a reproducibility archive. Copy the exact DEV-selected model pages and overlay, validated original data and curriculum splits, independent audits, curated aggregate results, and the Python source. Map dataset splits explicitly. Verify source and artifact hashes, a deterministic archive round trip, and offline hosted-interpreter-free Python extraction plus local native ADJ replay. Publication is a separate action.

## Targeted symptom heads and span proposal controls

Add a second reproducible synthetic curriculum that varies assertion for the
same observed cue and includes family, history, and administrative
lookalikes. Refit the confusion-present, dyspnea-uncertain, and
sweating-present heads on TRAIN, with the original router and untargeted
heads fixed. Use DEV for calibration and native ADJ agreement checks.

Attribute errors to candidate coverage, routing, or the reader. Benchmark
an opt-in symbolic span proposal and assertion guard as a separate
architecture control on embedded and coreference-style phrasing. Extend
provenance diagnostics to identify which evidence came from this guard.
Hold the native ADJ interpreter and rulebook fixed. Score the already
frozen independent audit after DEV selection and report all regressions.

## Alternative learned assertion architecture

Compare a shared hidden-layer assertion classifier with the scalar NN58
refit and symbolic control. Keep the router, other expert pages, and ADJ
rules fixed. Train on synthetic TRAIN with historical and attribution hard
negatives. Choose configurations on ordinary and embedded-span DEV. Evaluate
the frozen candidates on independent prose and report the span-coverage ceiling.

Place the numeric matrix in the existing symptom page. Keep only scalar
scores and proposed byte ranges between expert loads. Verify exported CPU
predictions and replay after eviction and reload.

## Public injury-surveillance stress test

Use the official 2024 CPSC NEISS TSV as a separate out-of-distribution
input. Verify the archive digest. Freeze a random cohort and a distinct
literal-cue cohort by reproducible sampling before model inference. Use
the exact same pooled reader for both synthetic and real inputs. Report
only cohort sizes, activations, paging counts, and UTF-8 byte-span integrity.
Exclude narratives, case identifiers, and per-record outputs from release
artifacts. Interpret the results as a stress probe without gold annotations.

## Prose routing and learned span windows

Train a sentence-aware four-head router with punctuation-separated segments
and compare it against the original router with and without segmentation.
Train four independent span classifiers with lexical support, historical
context features and a null class. Use synthetic prose variations of TRAIN
evidence and distinct prose scaffolding around ordinary DEV evidence.
Evaluate frozen configurations with both routing policies.

When sentence splitting adds candidates, select the prose path. Keep the
compact path for ordinary notes. Store the additional router in the resident
router file and each span matrix in its own expert page. Combine the two
exports without extra resident weights. Submit exact original UTF-8 byte
offsets to the same native ADJ interpreter. Compare the frozen prose audit
and public NEISS probe without selecting parameters on either.

## Hybrid release and replay sequence

Package the hybrid model and five page digests with the complete synthetic
TRAIN provenance, explicit Hugging Face dataset splits, and an independent
prose audit. Include a short synthetic request sequence that exercises
page loading and eviction and produces a native ADJ proof. Keep external
data off the release and include only approved aggregate stress metrics.
Record the one-command training reproduction and validate model replay
in an isolated, offline Python environment.

## Optional context-gated enclosed evidence

Train auxiliary specialist classifiers on complete quoted or parenthesized
windows and a resident attribution gate on phrase-matched contexts. The
gate sees the preceding and following sentence context and excludes the
enclosed phrase. Generate matched current-patient and out-of-scope notes
in synthetic TRAIN, select the gate on DEV, and freeze it before independent
paired audit scoring. Reuse the same pager and language runtime.

An optional export stores the gate with the selective configuration and
the auxiliary classifier within its existing expert page. The gate filters
windows before scoring. Each routed page evaluates its own surviving
windows while it is resident. Only scores and offsets survive eviction.
Keep the default release unchanged for this experiment. Report attribution
controls, missed findings, exact native agreement, and expert-call counts.

## Optional prose span repair

Compare paired synthetic training arms with identical note bytes, typed
findings, candidate samples, seeds, and model widths. One arm cites the exact
inline fragment. The other cites its full containing sentence. Leave the
complete-sentence and compact training references paired. Include shifted
spans and identical wording attributed to other people, earlier visits,
retracted observations, or hypothetical entries as negative examples.

The optional version-one profile lives in inline.json. It selects a score
threshold of 2.0, a label margin of 1.0, and an exact SHA-256 digest for each of
the four files under inline-experts. Each expert's existing JSON and new NPZ
form one resident cache entry. Verify and decode the same NPZ bytes on a miss
before adding that entry. The profile accepts bounded, uncompressed arrays
with the declared float32 shapes and rejects missing, malformed, or swapped
weight pages. The original reader works without NumPy when the profile is
absent.

On the existing prose route, generate candidate intervals of at most 28 tokens
within a paragraph. Bound the dense scoring work in batches and retain five
scalar candidates per expert. The selected policy refines a nested locator
only when the field and state agree and the revised citation avoids another
finding. It can add a finding for a missing field when its source interval is
disjoint. Evaluate each proposal against the unchanged incumbent facts
before interval selection. Skip no-op locators and proposals that the
same-state repair policy would discard. Choose the compatible subset with
the greatest sum of scores above the configured threshold. At most one
proposal per field can be selected, and selected byte intervals cannot
overlap. Break ties deterministically in end-offset order. This keeps a
duplicate field or a blocked state from excluding a valid citation.
The same UTF-8 source bytes and native ADJ rulebook define the evaluation
target.

Freeze the profile and thresholds before a fresh authored evaluation.
Report exact typed spans, false findings, native result equality, source
citations, and observed cache transitions. Compare learned with forced
routing and verify exact output parity with resident limits one and two.
Keep generated notes, trained pages and release bundles in the private
research artifacts. Publish only code and aggregate results in this package.
