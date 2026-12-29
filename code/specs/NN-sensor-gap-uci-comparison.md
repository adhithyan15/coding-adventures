# NN — bounded UCI 374 sensor-gap comparison

## Purpose and boundary

This specification defines one fixed real-data comparison over the first
8,640 rows of the verified indoor profile produced by
`load_uci374_indoor_v1`. The caller supplies canonical CSV member bytes. The
comparison has no ambient I/O and keeps the supplied bytes out of reports. It
uses the existing task masking, projection, scaler, baseline, native training,
and scoring mechanics through explicit injected collaborators. It does not
claim population performance, field readiness, novelty, or release clearance.

The source is UCI Appliances Energy Prediction dataset 374, Candanedo (2017),
DOI 10.24432/C5VC8G; related article DOI 10.1016/j.enbuild.2017.01.083.
The source page is https://archive.ics.uci.edu/dataset/374/appliances+energy+prediction
and the stated license is CC BY 4.0
(https://creativecommons.org/licenses/by/4.0/). Preserve attribution,
modification notes, and timezone `UNKNOWN`. The profile uses indoor channels
only and excludes weather, lights, appliances, date, T6, and RH_6.

## Public contract and fixed identities

Expose `run_uci374_comparison_v1(csv_bytes, *, projector,
candidate_factory, scorer)` from `sensor_gap_comparison`. Return a frozen,
slot-based result. Keep input bytes transient. Reuse
`load_uci374_indoor_v1` as the canonical source boundary; do not add another
loader, model trainer, package, host capability, or data copy. Collaborators
are explicit arguments and no global, environment, filesystem, or network
state is read.

Fix source identity to UCI 374 and the canonical member identity enforced by
the loader. Fix preprocessing identity to the ordered eight baseline features,
training-only population scaling, and residual `T4 - preceding_T4`. Preserve
the member attribution, license, transform, source row range, generator IDs,
role schedule, scaler values, checkpoint digests, every attempted seed, and
failures in immutable result records.

## Chronological role schedule and masking

Use the loader's exact assignments: train `[0,5184)`, validation `[5184,6912)`,
and test `[6912,8640)`. The single UCI series ID occurs in all three roles;
map by assignment role and row bounds, never by a synthetic series ID.

Within each role `[a,b)`, schedule three blocks. For `i` in `0,1,2`, compute
`origin = a + i * ((b-a)//3) + 48*i`. Use starts `origin+36`, `origin+84`,
and `origin+144`, with lengths 3, 12, and 36. The starts are respectively
36, 5220, 6948 for the first gap in train, validation, and test. Each context
and gap stays in its block. There are nine gaps and 153 residual targets per
role, with horizon target counts 9, 36, and 108.

Mask both T4 and RH_4 with the existing `mask_gap` operation. Before projection
or baseline comparison, remove both target values and label-availability
flags. Derive the anchor from the observed preceding T4, which is the first
feature. Keep labels in a separate path. Use the existing fallback and
abstention behavior and reject unexpected missing features in this complete
profile. Fit a fresh population scaler on the nine training gaps for each
arm; transform validation and test with that arm's frozen scaler.

## Fixed arms and training

Evaluate three prespecified arms in order: real blocks `R0,R1,R2`; synthetic
blocks `S0,S1,S2` from the exact first three training series and split of the
existing five-series generator; and mixed blocks `R0,S1,R2`. Synthetic gaps
match the starts and lengths above, with the established anchor 81 for the
second gap. Do not use synthetic validation or test series. The mixed arm is
whole-block substitution with 102 real and 51 synthetic training targets; it
is not an augmentation claim. Keep the arm source IDs and source row keys.

Use the fixed candidates linear 8→1 and tanh4 8→4→1 with seeds 7, 17, and 27.
For each arm and seed call the existing public `train_candidate` with 256
cyclic updates, batch size 32, and learning rate 0.01. Do not add a trainer,
fit on validation or test, retry, select a best seed, or drop a failed seed.
Restore successful step-256 data-only JSON checkpoints with
`DenseNetwork.from_checkpoint`. The 18-fit schedule has a fixed successful
training MAC total of 13,565,952 (3 arms × 3 seeds × (262,144 linear +
1,245,184 tanh4)). Capture slots 0, 128, and 256 for every attempt: 54 slots
maximum and 70,848 encoded bytes maximum. Track numeric parameter payload
bytes separately from checkpoint JSON and runtime memory. Retain no step
histories. A proposed local watchdog is 900 seconds and 1 GiB RSS; these are
unmeasured stopping caps, not measured resource claims. A candidate family is
eligible only when all three seeds succeed with identical ordered paired keys.

Score with injected `scorer` using one 153-error request per seed. Validation
keys are real `(series_id,start,offset)` keys and agree across arms. Compute
family MAE as the mean of the three equal-count seed MAEs. Keep each seed's
nearest-rank p95 and each horizon's tails; do not average quantiles to claim a
pooled p95. Keep carry-forward and neighbor-change controls. Compare the same
simple predictions across arm networks.

## Lock and test boundary

Complete all validation scoring first. Lock the strongest simple rule or
eligible arm-specific linear model by validation MAE, then parameter count,
family name, and arm name in ASCII order. Lock the preferred eligible tanh4
arm by the same ordering. Freeze a roster containing each of the three
prespecified eligible tanh4 arms and the one common simple lock before
constructing any test gaps. Score every locked contrast once on the same real
test keys. Test results cannot change locks or roster.

Retain each attempt with its arm, failure and partial cost bounds; each arm's
ordered source IDs, fitted scaler, and train-record digest; per-role coverage
and fallback counts; the validation lock and frozen test roster; and every
per-seed score. Keep per-seed p95 and horizon p95 values separate. Record
paired differences by horizon and per-block means with their range. Keep
negative results. Blocks are descriptive; rows and seeds are not independent
houses. Reuse of these test periods is exploratory.

Return one immutable fixed-step trace for the first real test key when a tanh4
arm survives. The trace contains its observed eight-feature vector, preceding
T4 anchor and anchor step, selected arm/seed, predicted residual correction,
reconstructed estimate, measured value and error, plus the common simple
lock's prediction and paired error difference. This is an explanation of one
scored point; it does not change the roster or summarize field performance.

## Verification and limits

Use canonical member bytes only through the external caller harness; never
commit the 11,979,363-byte CSV. Independent training oracle inputs are the
153 train records, each serialized as eight raw features followed by residual
as little-endian binary64, without a header. Its SHA-256 is
`42353663aa6ab1372713d76ac334577053aaf0474cc1533bf9e454735c148e04`.
The first raw feature vector begins `(20.9966666666667, 1, 0, 0, 0.0675,
-0.0825, -0.29, 0)` and its residual is approximately `+0.17` °C. Training
scaler means for preceding T4 and elapsed time are 19.000326797385622 and
14.705882352941176. This oracle reads no held-out numeric labels.

Offline tests use owned rows and explicit fresh collaborators. Include
negative controls for masked/future input perturbations, shuffled training
labels, held-out labels, reversed test scores, seed failure, malformed score
outputs, checkpoint drift, member rejection before factory work, and exact
tie ordering. Test bootstrap properties and preserve the synthetic suite.

A single house and artificial gaps do not establish performance on other
buildings, real failures, deployment safety, causal effect, novelty, weight
licensing, or a release result. Broader robustness, replication, telemetry,
and release gates remain outside this comparison.
