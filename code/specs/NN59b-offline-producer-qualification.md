# NN59b: offline producer qualification and eleven-asset export

Owner: [#21367](https://github.com/adhithyan15/coding-adventures/issues/21367),
under [#21271](https://github.com/adhithyan15/coding-adventures/issues/21271).
This specification adds no implementation, run, test execution or grant. The
existing [NN59](NN59-scalar-affine-vm-experiment.md) producer, oracles, formats
and license choices are reused. A local dependency stack supports development
and controlled tests only; it is not actual merged-source producer evidence or
public-ready bytes. No new trainer, archive, downloader or twelfth asset is added.

## Boundary and inputs

The future narrow driver orchestrates existing CLI `train`, `resume` and `infer`
through an explicit application/controller boundary. Reusable admission/export
logic consumes immutable bytes and explicit records, returning a bounded flat
asset map and evidence decisions; it acquires no git, process, network, clock,
environment or filesystem service. The controller supplies only selected source/
tool inventories, fixed argv/cwd/test identities, bounded execution observations,
selected ten-file reads and create-only output handles. No general service
container, ambient discovery, shell command string or arbitrary path is accepted.

The existing training FS/stdout manifest and its exact mode reads/writes stay
unchanged. The CLI receives context as its existing literal `--context-json`
argument. Source/tool collection and child-process supervision belong to an
already authorized controller with independently reviewed narrow capabilities,
not a new grant minted by the core. If the selected boundary cannot safely
provide an operation, report `UnsupportedControllerBinding` before execution.
The optional HTTP binding and #21360 are not prerequisites: offline work and
controller GitHub operations retain their own acceptance lanes.

Use these data contracts, without replacing the existing payload schemas:

| Input | Required identity and bounds |
| --- | --- |
| Expected source | Full40-hex source revision and sorted exact source/dependency path+SHA-256 inventory; retain NN59's16-source-record/context4096-byte caps, never truncate a larger actual closure. |
| Tools and test plan | Exact interpreter executable digest/version/ABI/platform, argv tokens, cwd, selected test source hashes and exact expected test IDs; bounded explicit inputs, no inherited discovery fallback. |
| Execution observations | Actual exit/status, collected/executed test IDs/counts, normalized import origins and source digests, command/context digests, retained stdout/stderr/trace digests and oracle results. Exit0 or a supplied pass flag alone is insufficient. |
| Run bytes | Exactly the existing ten logical payload names, per-file caps and102400-byte aggregate; the selected run receipt is complete and its acceptance passes. |
| Evidence reference | Actual reviewed repository evidence bytes plus full evidence commit, immutable URL and independent digest, supplied/verified by the controller after its commit. No placeholder reference is admissible. |

Use the existing context, receipt/inventory and test-runner records wherever
applicable. Cap a qualification observation capsule at65536 bytes before decode,
with at most16 command records and256 unique test IDs (each at most128 ASCII
bytes). Each command record is exactly `{command_id, tool_id, argv, cwd_id,
returncode, selected_tests, executed_tests, stdout_sha256, stderr_sha256,
observations_sha256}`: at most32 argv tokens, each at most4096 UTF-8 bytes,
and at most8192 bytes for that command's compact record. Logical command/tool/
cwd IDs are ASCII identifiers of at most64 bytes; return codes are signed
32-bit integer tokens. Actual selected paths are controller
bindings, not core-discovered authority. Tool records are exactly `{name,
version, abi, platform, sha256}`, at most8, with48-byte names/64-byte version,
ABI and platform strings and canonical64-hex digests. Reject unknown/duplicate
fields, wrong types, bool return codes, nonfinite numbers and depth beyond8.
Retain raw stdout/stderr at most262144 bytes each and observations at most1MiB
per command, linked by digests; excess refuses, never truncates successful
evidence. These records are not a general certificate framework or a new release
payload. Changing source/tool/test/capability identities invalidates reuse;
identical old evidence retains its exact scope and matching byte identities.

## Actual producer versus test context

Existing public CLI tests deliberately use a zero source revision and synthetic
qualification contexts. Keep those fixture identities visible; never relabel
them as an actual producer or substitute their temporary output for a release.
The controller independently constructs the real source/tool/context inventory,
checks every listed byte and actual import origin, and supplies that context to
the real CLI. A source label and hashes supplied by the process remain unsigned
identity data, not source attestation. A context-size/closure excess reports
`UnsupportedSourceInventory`, not a reduced or invented inventory.

Reuse `PublicLifecycleCliTests`' real CLI/Fraction oracle/resume/inference
contract and its wrong-target/wrong-update controls. The selected plan must
identify these existing tests (plus applicable affected checks) by full IDs:
prefix each method below with `test_public_cli.PublicLifecycleCliTests.`.
`test_train_resume_and_offline_inference_match_independent_oracles`,
`test_wrong_vm_target_mutant_fails_the_independent_state_oracle`, and
`test_wrong_vm_update_mutant_fails_independent_fraction_state_oracle`.
The real producer must separately exercise its real context through those
oracles; zero-context procedural tests do not satisfy that observation. Do not
hardcode success from a historical test count or rerun unaffected old suites
and call them new implementation.

Require all400 fixed-order VM updates with inspectable program/executor identity,
independent prediction/loss/weight/bias comparisons and the declared tolerances.
Retain baseline, online/frozen evaluation and failures under NN59's exact task;
a decreasing loss alone is insufficient. Check actual VM update calls rather
than accepting host-computed updates or a forged trace. This is reviewed test
instrumentation, not proof against an adversarial producer. The sign rule
already solves these eight rows; the task demonstrates a lifecycle, not need
for learning or real-world generalization.

Run checkpoint137 continuation in a fresh process and compare remaining state,
metrics/cursor/order with uninterrupted execution. Run frozen inference in
another fresh process using exactly graph/state/inventory and selected input,
with the existing expected-inventory digest and finite1e-12 parity/row-order/
prediction contract. No held-out training or optimizer/autograd substitute is
admitted. New output IDs/roots are exclusive; preserve existing receipt-last,
no-overwrite/pinned-directory semantics and disclose their existing limitations.

## Evidence and export ordering

First admit the ten actual run files against execution observations and the
independently selected source/tool/context plan. Match every exact file length
and digest, receipt/context/dataset/config/graph/checkpoint/inventory identities,
and the complete producer/oracle/continuation/inference observations. Missing,
extra, modified, stale or redirected evidence/payloads reject. The pure existing
descriptor envelope check is necessary but cannot qualify opaque model bytes.

Retain a bounded reviewable producer evidence record in the repository, naming
actual source S, the ten-file inventory and exact observation/log digests. A
separate evidence commit E must exist and be reviewed before release creation.
E may follow S and must identify S explicitly, avoiding a self-referential
source/run/evidence hash. Do not include the future descriptor hash in evidence
whose own digest the descriptor contains. The controller verifies E's actual
committed bytes; the reusable core does not fetch GitHub or assume URL existence.

Only after that verified E reference, call the existing descriptor builder with
real intended-use/limitations and evidence URL/digest. Return exactly the ten
accepted files plus `release-descriptor.json`, at most8192 descriptor bytes and
110592 bytes total; retain its independent digest for later delivery. No private
stage, evidence/log file, model-card file or executable enters the eleven assets.
Evidence is a separate repository record, not asset twelve. Preserve MIT bundle,
CC0-1.0 dataset and CC-BY-SA-4.0 prose notices and NN59's immutable version rule.
A controller's separately reviewed create-only writer may export these exact
bytes; the pure core creates no paths or broader training authority.

## Future denial controls and incomplete gates

Before implementation, retain actual public-entry regressions and independent
oracles for zero discovered/executed tests despite exit0, missing/wrong test IDs,
redirected cwd/import roots, zero/false/stale source context, mismatched tool or
source bytes, skipped/forged VM updates and wrong derivative/target. Each refusal
must reach its named observer, not pass through an earlier unrelated failure.
Also test every omitted/modified ten-file position, wrong inventory/checkpoint/
descriptor digest, stale evidence, placeholder E, source-vs-evidence cycle,
nonfinite metrics, failed acceptance and no-overwrite collisions. Positive
controlled fixtures remain labelled local test envelopes. Include unit/property/
fuzz/coverage and applicable package Warrant/CWE obligations with honest scope.

Actual merged NN58/NN59 retained-source qualification and relevant successful
protected current-head checks (including the separate #21301 adoption lane)
remain future publication prerequisites. Local driver implementation/tests may
advance before those gates; they cannot claim merged producer qualification.
Report `UnsupportedTestObservation`, `UnsupportedEvidenceCommit` or
`UnsupportedMergedFoundation` when their required evidence is unavailable.
No self-declared mode/pass flag discharges those dependencies.

Source/SAT/typecheck/binary64/general CWE proof, empirical quality/hardware/parity
claims, actual release creation/upload/API readback, public-byte re-download and
fresh inference, and the Forme episode remain separate incomplete lanes. This
specification performs none. It introduces no dependency on the optional Python
HTTP backend and no new generator/certificate framework.

## First bounded runtime unit: local command/inventory admission

Implement only `run_local_command_check(plan_raw, payloads, *, execute) -> bytes`
in a pure program-local `producer_qualification.py`. This is not yet the full
producer/export driver: payloads here are controller-selected mechanical bytes,
not asserted to be the output of the observed command. The next integration
must consume actual fixed CLI output bytes and verify their receipt/trace/
oracle/resume/inference relationship before any producer-qualified result.

The plan is canonical ordered ASCII JSON, at most65536 bytes, exact keys
`format, mode, source_revision, source_files, tool, command, payloads`. Format
is `NN59-local-command-plan-v1`, mode exactly `LOCAL_DEVELOPMENT`, source a
nonzero40-lowercase-hex revision. Source files are1..16 sorted unique existing
context-style `{path, sha256}` identities. Tool is the bounded exact five-field
record above. Command is exactly `{command_id, argv, cwd_id, selected_tests,
test_origins}` with command ID `nn59-public-cli-qualification`; argv is exactly
`-m unittest -v` followed by a nonempty sorted selection of the three full IDs
specified above. Cwd ID is `nn59-tests`. Test origins are the corresponding
ordered `{test_id, path, sha256}` records, bound to the supplied source inventory.
Payloads are the sorted ten `{name, bytes, sha256}` records; actual immutable
byte-map values must match every record and all existing name/size caps.

`execute` receives only admitted immutable command JSON bytes. It must actually
be invoked once; it returns exactly `(observation_raw, stdout, stderr, events)`.
Observation is bounded canonical JSON with exact keys `format, source_revision,
source_files, tool, test_origins, command`; format is
`NN59-command-observation-v1`. Its command has the exact ten observation fields
above. Events are bounded JSON exactly `{format, collected_tests, tests}`,
format `NN59-local-test-events-v1`; tests are exact `{id, outcome}` records.
Collected/executed IDs must equal the selected nonempty plan and every outcome
must be `pass`. Event IDs must match observation executed IDs and raw stdout/
stderr/events digests must match their observation fields. Source/tool/origin/
argv/cwd identities must match the independent plan; all record/key/type/depth/
size limits above apply. Reject zero tests even if process exit0. No observation
or callback is self-authenticating: a lying executor can forge records.

Return only `NN59-local-command-admission-v1` with immutable literal status
`LOCAL_DEVELOPMENT`, `publishable: false`, `producer_qualified: false`,
`descriptor_admitted: false`, `evidence_commit: null`, source/command identity
and the matched mechanical inventory. There is no evidence-E/descriptor/release
admission argument or output in this unit. Test attempted mode/field promotion
and preserve the distinction between actual executor observations and fixtures.
One focused existing real CLI-oracle test and an actual zero-test command may
exercise the test controller, labelled local; neither blesses unrelated supplied
payloads. No new showcase training run is required. Full producer semantics,
backend qualification, merged foundations/protected CI, E and delivery remain
separately Unsupported or incomplete. Existing19/4 Warrant suites stay unchanged;
this admission unit adds no source/SAT/general-CWE proof or new authority.

## Second bounded runtime unit: local captured-output binding

`run_local_producer_output_check(plan_raw, *, capture) -> bytes` consumes one
explicit capture collaborator, called once with admitted immutable plan bytes.
There is no separately supplied payload-map argument. The collaborator returns
exactly `(observation_raw, files, checkpoint137_raw, resumed_files, inference_raw)`:
actual selected CLI observations, the actual complete ten-file map read from its
exclusive full-run output, the selected137 checkpoint, the resumed ten-file map,
and the fresh frozen-inference bytes. A collaborator can still lie; this binds
records and semantic relationships, not honest backend/source execution.

Before adding bounds, an existing positive public-CLI oracle was measured using
real nonzero local source `2ceaff563839ad33beb35b4e49ac3f047edc5f8e`:
14 source records, contexts2905–2911 bytes, ten files43643 bytes, receipt23420,
checkpoint13540, trace4439, full400-call observations145996, prefix13749626 and
remaining26396371 bytes. Eight child-command observations total321061 bytes.
These are LOCAL measurement bytes, not publishable producer artifacts. The new
unit retains the4096 context/16 source/ten-file caps and bounds its canonical
observation capsule at1MiB before decode; no truncation or fallback inventory.

The canonical plan is at most65536 bytes and has exact ordered keys `format,
mode, source_revision, source_files, tool, context, inputs, test_origins, commands`.
Format is `NN59-local-output-plan-v1`, mode `LOCAL_DEVELOPMENT`, revision nonzero.
The existing source/tool contracts apply. Context passes existing validation,
matches the expected revision/runtime and its complete source inventory is a
matching subset of independently selected plan records. Inputs are the sorted
three `{name, bytes, sha256}` records for dataset/config/graph. Test origins pin
the existing positive public-CLI test and instrumented CLI source bytes from the
plan inventory. Missing actual closure or size excess is unsupported, never
reduced. The five ordered command IDs are `full`, `checkpoint`, `prefix`, `resume`,
`infer`; each plan record is exactly `{command_id, argv, cwd_id}`, cwd
`nn59-root`,32 tokens at most4096 UTF-8 bytes each and8192 compact-record bytes.
These are selected controller bindings, not core filesystem authority. The infer
plan uses one literal `<inventory-sha256>` token, replaced only by the verified
captured inventory digest when comparing actual argv. Contexts use the existing
full-run/checkpoint-137/prefix-137/resumed-run test procedure; every supplied
literal context must equal its expected run-ID projection.

Observation keys are exactly `format, source_revision, source_files, tool,
test_origins, tests, commands`; format `NN59-local-output-observation-v1`. The
single expected existing public-CLI test ID must have outcome `pass`. Command
records are exactly `{command_id, argv, cwd_id, returncode, stdout, stderr, steps,
compilations, forwards}`. Exact order/argv/cwd and zero integer return codes must
match the independent plan. Stdout/stderr are reversible UTF-8 text of at most4096
bytes each for this fixed CLI, retained separately by the controller as raw
bytes; their canonical capsule digest binds these records. This narrower status
profile does not alter the first command unit's larger raw-stream limits.
Actual tests/loaded source/tool origins still need a conforming controller;
matching labels are not attestations. Unknown fields and malformed/nonfinite/
oversized observations reject through the existing bounded JSON parser.

Reuse descriptor ten-file/crosslink helpers without creating a descriptor or E;
existing context/dataset/config/graph admission and checkpoint restoration
without retraining; existing frozen `infer`. Bind receipt context, all hashes,
model/executor/sequence/cursor, final checkpoint snapshot and VM-state; all400
ordered actual steps and the137-prefix/263-suffix relationship; online/frozen
metrics and the actual fresh inference output/compiled forward projection.
Arithmetic admission is a fixed observed-affine transition validator, not a
trainer API. Every prediction, loss and before/after weight/bias field is finite
and checked at the existing1e-12 absolute tolerance, with exact cursor/order and
state chaining. Static instruction bytes are not a substitute for actual calls.

Extend only the existing test-side fixed-affine Fraction recurrence to expose
400 expected pre-state/prediction/loss/post-state records independently of VM or
TrainingRun expected-value calls. The old evidence covered final rational state
and selected metrics; it is not silently upgraded to all400 arithmetic checks.
Retain six single-field numeric tamper controls plus wrong target/update,
missing/reordered call, resume and inference drift, with recomputed enclosing
observations so the intended semantic observer rejects rather than an unrelated
hash/setup check. Include capture-A/context-or-payload-B, every file position,
source/tool/test identities, malformed/capped data and one actual existing-CLI
local integration. A missing new API regression is feature absence.

Return only local diagnostic identity/digest decisions: status `LOCAL_DEVELOPMENT`,
`publishable`, `producer_qualified`, `descriptor_admitted` all false, E null. The
complete semantic capsule and exact source/test bytes determine reuse. No new
trainer, dataset, descriptor, output asset, capability grant, HTTP binding or
public producer/release/Forme/source/SAT/CWE/platform claim is added.

The existing lifecycle JSON profile has128-byte generic strings and depth6;
measured literal CLI context tokens require2905 bytes and the observed capsule
nests parameter maps at depth7. Reusing that profile refused the positive plan
before capture. This is an integration/profile refusal, not a numeric mutant.
The second unit alone therefore uses a separate bounded JSON front end: the
existing strict numeric/duplicate-key hooks, canonical ASCII bytes, pre-decode
nesting at most8, at most32 fields per object,128-byte keys and4096-byte string
values. Exact record/path/tool/command/array cardinality checks still narrow each
field afterward. The first unit and lifecycle parser limits stay unchanged.

The new test-side capture controller itself is an executing selected source,
`tests/test_producer_output_binding.py`. The measured new selected closure is
therefore14 context sources plus public-CLI test, instrumenter and controller:
17 records. The second unit ONLY permits at most17 plan/observed source records
and pins a third exact origin `{test_id: nn59-local-output-controller, path,
sha256}`. This deliberately changes that new plan's earlier16-source assumption
before implementation; no record is dropped. Existing context16/4096, first-unit
source16, tool/command limits and application grants remain unchanged. Source
and import/backend attestation beyond this declared selected inventory remains
incomplete; supplied matching records cannot establish that larger claim.

### Captured inference container and numeric-kind boundary

The second unit's ordinary malformed JSON containers must raise its declared
`ContractError`: validate `compilations` and `forwards` list types before `len`
or indexing. Null, boolean and integer containers are not observations. Retain
six actual unexpected-TypeError regressions (both fields times null/true/0)
before repair; a parser/setup rejection is not the intended observer.

Frozen compiled/forward edge weights admit finite JSON integer or float tokens
with the exact expected numeric value. Thus integer1 and float1.0 are equivalent
representations of the fixed unit edge; boolean true is never a numeric weight.
Reject boolean-as-number before Python equality, without imposing a new
float-only rule or widening the existing exact projection comparison. Retain
actual compiled and forward boolean-unit-edge false-admission regressions and
integer1 compatibility positives before repair. Existing scalar step/input,
version/cursor and old JSON profiles remain unchanged.


## Installed CLI three-input bindings (LOCAL #21367)

Train and resume additionally accept exactly `--dataset-file`, `--config-file`,
and `--graph-file`. All three must be present together or all absent. Absence
preserves the existing checkout defaults byte for byte. Presence is tested
against `None`, before any reads: an explicitly empty string is invalid and must
never fall back to a checkout path. Repeating any selector is rejected as
ambiguous. Infer retains its existing explicit bundle/input contract.

At the outer application boundary, each selected path binds exactly one logical
input to the existing `_read_bounded` / `_ReadScope` bridge, with `MAX_INPUT`
4096 bytes per input. Ancestor pinning, no symlink following, regular-file,
identity and size checks remain unchanged. No root selector, directory listing,
wildcard, sibling, write, discovery, process or environment grant is added to
reusable code. The manifest names three caller-selected exact read resources
as alternatives to the fixed checkout resources. Interface generation,
independent effects and OS confinement remain unsupported gaps. The resulting
three raw byte strings enter the existing `RunInputs` and `TrainingRun`; no
trainer, schema, numeric rule, context/output cap or release asset changes.

Before implementation retain both an actual old-wheel no-flag missing-input
observation and a regression expecting successful explicit bindings against
that wheel. An argparse unknown-option exit is feature absence, not a numeric
negative control. Retain boundary checks for every partial subset, explicit
empty values, repeated selectors, malformed and oversized inputs, nonregular
files, symlinks and selected-resource attenuation, with no output commit on
pre-input rejection. Deterministic generated cases have recorded seeds/bounds.

An explicitly injected test execution profile may reuse the existing three
`PublicLifecycleCliTests` oracle bodies. It binds an absolute private installed
interpreter, `-B -I`, a neutral cwd and whitelisted environment without
`PYTHONPATH`, `PYTHONHOME` or checkout bootstrap. Train/resume append the three
exact physical input flags; test-only instrumentation executes by an explicitly
selected file and imports the installed packages. Retain full physical argv,
cwd/environment, stdout/stderr, VM calls and module origins. Freeze real
nonzero source contexts separately from legacy zero-context fixtures. Compare
instrumented and plain execution,400 ordered updates/2400 Fraction fields,
checkpoint137/resumed263 and fresh frozen inference; wrong-target/update
controls must reach their independent arithmetic observer.

A changed application requires a newly built noneditable app wheel and a fresh
private runtime. Providers may reuse wheels only after exact source/metadata
identity checks. Record source/tool/wheel/RECORD/runtime identities separately
from executions. The limited source-built CPython3.13.17 ZIP-wheel profile is
not full stdlib, resolver, native backend or platform qualification. Keep actual
optional-module and trust gaps visible.

These captures are LOCAL developer evidence only. Preserve the existing
`NN59-local-output-plan-v1` argv/admission contract unchanged: never strip new
flags or isolation prefixes to fit it, widen its caps, or call the installed
profile admitted by v1. A later installed admission variant needs its own spec
and RED. This increment has no public producer, descriptor, evidence E, release,
Forme, source/SAT, general CWE or hardware claim; public gates remain separate.
