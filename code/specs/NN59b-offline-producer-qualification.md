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

### Current-commit source binding (LOCAL #23762)

Before `actual_controller` calls `case.setUp`, allocates a run root, or returns
a plan, bind worktree bytes to one current full commit and tree. The exact
selected role/path set is frozen from E base `0c1d540491143fca56c715c2450fed2bdaec5bb8`:
context source paths `code/datasets/scalar-threshold-v1/generate.py`,
`code/packages/python/neural-graph-vm/src/neural_graph_vm/__init__.py`,
`code/packages/python/neural-network/src/neural_network/__init__.py`,
`code/packages/python/multi-directed-graph/src/multi_directed_graph/__init__.py`,
`code/packages/python/multi-directed-graph/src/multi_directed_graph/multi_directed_graph.py`,
and `code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/__init__.py`,
`code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/__main__.py`,
`code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/cli.py`,
`code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/lifecycle.py`,
`code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/producer_qualification.py`,
`code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/release_descriptor.py`,
`code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/release_read.py`,
`code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/release_read_http.py`,
and `code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/release_state.py`;
test source paths `code/programs/python/scalar-affine-vm-experiment/tests/test_public_cli.py`,
`code/programs/python/scalar-affine-vm-experiment/tests/instrumented_cli.py`,
and `code/programs/python/scalar-affine-vm-experiment/tests/test_producer_output_binding.py`;
input pairs `dataset.jsonl` → `code/datasets/scalar-threshold-v1/rows.jsonl`,
`graph.json` → `code/programs/python/scalar-affine-vm-experiment/graph.json`,
and `run-config.json` → `code/programs/python/scalar-affine-vm-experiment/run-config.json`.
Do not derive this selected set from a recursive glob.
For each path, match the tree's exact blob ID and mode to no-follow bytes and
regular-file mode; pin device/inode across the bounded read. Reject missing,
extra, duplicate, redirected, symlinked, replaced, mode-changed, or changed
bytes. Include a negative control replacing one required path with an
unselected same-count path.

Observe commit/tree before reads and after all reads. Any initial mismatch
refuses before `case.setUp` or run-root allocation. Caps are 262144 bytes per
source, 4096 per input, and 1 MiB total. Build plan identities from validated
bytes/tree records, never a later mutable reread. After setup, reobserve
commit/tree immediately before plan exposure; drift then cleans the owned
fixture/root and refuses without capture or plan. Preserve context/provider
identity and default selection. A clean selection returns the ordinary plan
with zero captures.

Use a narrow injected Git reader: fixed argv, minimal environment, no shell,
network, lazy fetch, repository hooks/pagers/fsmonitor/external diff, bounded
output and I/O, deadline, and owned cleanup. Keep the existing bounded no-follow
reader for files. Incomplete tree mapping or unsupported host operations refuse
as `UnsupportedControllerBinding`; never fall back to unrestricted discovery.
This checks current local consistency, not an atomic snapshot, installed-source
attestation, or hostile-process sandbox.

Retain a genuine pre-fix false admission: change one selected source/input
while the revision names current commit, and show planning is reached. After
repair, the same change refuses before setup/capture; a clean repo returns a
plan with zero captures. With fixed seed, exercise all 20 paths plus missing,
extra, duplicate, exact/one-over caps, symlink/mode/inode, and commit/tree drift.
Use injected readers for deterministic races and unsupported-host controls, a
real read-only Git control, and a test-owned repo. Do not patch globals, checkout
root or environment. Denials must reach source binding, not fail earlier. Code
acceptance requires applicable CWE-22/59/367/400 checks, at least 95% changed
implementation line and branch coverage with zero exclusions, and independent
CODE and SECURITY review before publication.

A test may inject a narrow selector factory to make `selector.close()` fail.
For this control, a test may also inject a process-spawn recorder that delegates
unchanged to the real `Popen` call and retains the returned child handle; argv,
environment, and executable stay fixed by the observer. The Git observer must
still attempt to stop and reap its owned child and close both captured pipe
streams; cleanup errors are secondary to the first query or selector-close
error. This is a deterministic cleanup control, not a hard process-preemption
guarantee.

For deterministic LOCAL controls, the private Git observer may accept three
narrow optional collaborators: `git_locator`, `process_cleanup`, and a monotonic
clock. Their production defaults are `shutil.which`,
`_clean_probe_process_group`, and `time.monotonic`. The locator is called only
for `git`; its returned executable path must still resolve to a regular,
executable file. It cannot change argv, the minimal Git environment, or grant
network access. Cleanup receives only the observer-owned child handle and keeps
the existing bounded stop/reap behavior; a failure must not prevent attempts to
close either captured pipe or replace an earlier query/selector error. The
clock supplies elapsed-time readings only and preserves the existing per-query
and overall deadlines. These injected collaborators are trusted test seams,
not broader host-service authority or evidence of native coverage.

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

## Installed captured-output admission (LOCAL, separately versioned)

Extend only `run_local_producer_output_check` with an explicit installed branch.
Its formats are `NN59-local-installed-output-plan-v1`,
`NN59-local-installed-output-observation-v1` and
`NN59-local-installed-output-admission-v1`. Old output-v1 keeps all its exact
keys, commands, formats, caps and result. Never strip installed argv, convert it
to old argv, or invoke old command admission as a substitute. Both branches
reuse the same post-profile payload/step/checkpoint/metrics/inference checks.
The capture callback still receives the admitted immutable plan once and returns
exactly `(observation_raw, files, checkpoint137_raw, resumed_files, infer_raw)`.

The new plan has exact ordered keys `format, mode, source_revision, source_files,
tool, context, inputs, test_origins, commands, installed`. Existing source/tool/
context/input contracts apply: context at most16 records/4096 bytes, selected
source inventory at most17. Retain all sources by extending existing modules.
Installed test origins are the three existing `TESTS` IDs (each bound to the
same public-test source hash), then instrumenter and controller, exactly five.

`installed` has exact ordered keys `format, executable, cwd, site_root,
instrumenter, log_root, input_files, artifact_manifest_sha256,
qualification_sha256`. Its format is `NN59-installed-zip-profile-v1`, selecting
only the already exercised source-built CPython3.13.17 ZIP-wheel profile
(`tool.version`3.13.17, ABI`cpython-313`, platform`linux`). Physical paths are
nonempty absolute POSIX data strings at most4096 UTF-8 bytes, without empty,
`.` or `..` components; no library acquires filesystem authority. Input files
are exactly three ordered `{name, path}` records in logical-name order
`dataset.jsonl, graph.json, run-config.json`. Digests are nonzero SHA-256.

Before installed runtime observation or setup, the test controller uses the
runner's explicit source revision when supplied, with the environment value
as the fallback. The selected revision must match the owned installed
profile's source revision. An injected recorder can verify this ordering in
ordinary controller tests without executing the selected interpreter. These
checks cover revision consistency. Full source and input byte binding and
post-plan equality for the installed controller are separate requirements.

Before any installed interpreter probe or selected ordinary input read, the
installed controller asks the existing fixed Git metadata observer for its
canonical current `(HEAD, tree)` pair. The pair must have the existing canonical
full lowercase object-ID shape and HEAD must equal the runner revision and
selected profile revision. This pre-probe gate reads only repository commit/tree
metadata; selected source bytes, tree entries, input roles, and retained inputs
remain governed by their separate later gates. The installed controller accepts
the same injected metadata observer used by `actual_controller`; production
continues to use `ROOT` and the fixed observer.

After that initial metadata pair is validated and before ordinary input
preflight or the interpreter probe, bind bytes and Git mode for exactly the 14
fixed context-source files and three fixed test-source files to entries in the
selected tree. Use the existing bounded reader and per-file 262144-byte and
aggregate 1048576-byte caps. The installed gate must not enumerate or read the
three input-role rows; those remain in the legacy source-plus-input binder and
existing ordinary-input gates. Share the legacy selected-tree row validation,
read, mode and blob-hash checks, and keep its 20-row behavior and the captured
plan format unchanged. Inert tests use an explicit fake source reader and the
existing fake Git observer; production defaults remain the fixed `ROOT`
observer and bounded reader. The additional source-only synthetic controls
live in the declaration-only file
`code/programs/python/scalar-affine-vm-experiment/tests/installed_source_only_preflight_control.py`;
its filename is outside stock unittest/pytest discovery. Only the explicit
reviewed AST-scoped runner executes those named controls, with no runtime
import of the controller test module or of a harness.

Before the inert-capable runtime probe, after the selected revision matches the
profile and the pre-probe commit/tree gate succeeds, ordinary input preflight
reads each of the three explicitly selected dataset/config/graph paths exactly
once through the existing pinned bounded regular-file reader at its existing
4096-byte per-input limit. The controller
derives each plan input's byte length and SHA-256 from that same returned byte
string. This small preflight preserves the installed profile's existing input
names, path ordering, argv flags and qualification behavior; it does not add
source/context/plan binding or claim a complete installed-source snapshot. Its
local controls use three opaque synthetic files, checking ordinary positive
inputs, an equal-size bound and an over-limit refusal before the inert probe.

After the inert probe returns a runtime record that passes the existing runtime
label, ABI and platform pin checks, but before constructing the installed CLI
test case, read the same three selected input paths again through the same
4096-byte bounded regular-file reader. Require the ordered names, byte lengths
and SHA-256 digests to equal the pre-probe snapshot. A mismatch fails closed
before a case, plan or capture callback can escape. A test-only case factory
boundary may observe this gate using opaque temporary inputs and an inert probe;
that boundary does not execute the selected interpreter or enter case setup.
This post-probe gate covers selected input consistency only. It does not bind
source, context or the completed plan, and does not establish the later
pre-return cleanup guarantee.

Immediately before `installed_controller` returns its plan/capture pair, repeat
the same bounded read of the three selected ordinary input files and require
the ordered name, byte length and SHA-256 records to equal the pre-probe
snapshot. The final check occurs after plan construction and before either the
plan or capture callback can escape. A mismatch or read failure refuses the
handoff and invokes the owned case cleanup exactly once; successful handoff
does not clean the case and preserves the existing callback lifecycle. Keep
this final gate limited to selected input identities. Full source, context,
command and completed-plan binding remain separate requirements.

After the final selected-input identity check and before either the plan or
capture callback can escape, re-observe the canonical current `(HEAD, tree)`
pair with the existing revision/tree validator. Require both object IDs to equal
the pair admitted before the interpreter probe. A wrong HEAD, changed tree with
the same HEAD, malformed pair or observer refusal fails closed under the
existing owned-case cleanup exactly once. The injected controller tests reuse
the same fake observer for both observations. In production, the later query
uses the fixed `ROOT` observer with a fresh bounded deadline so probe and plan
assembly time do not consume its Git allowance. This later metadata gate reads
no selected tree entries or source bytes and does not change input roles.

After that final input identity check and matching handoff `(HEAD, tree)` pair,
rebind the same 17 fixed source-only roles to the selected tree immediately
before returning the installed plan/capture pair. Reuse the source roles,
repository root, validated tree, bounded reader and selected-tree validation
from the opening source-only gate; use the already-created fresh handoff Git
observer for selected tree entries. This catches byte or mode drift that
occurs after opening admission, without enumerating input roles or changing the
plan. A mismatch or read failure returns no plan or capture and invokes the
owned cleanup exactly once. A stable match preserves the existing handoff and
leaves cleanup ownership with the returned capture callback. Inert controls
make the source reader drift only on its second 17-role pass and verify the
opening pass succeeds, late drift refuses and cleans the owned fake case, and
matching source identities hand off normally without calling capture.

For inert controls, the existing injected case factory is accompanied by
minimal explicit context and source-identity provider seams. Production defaults
retain the existing context construction and source reads. Controls use only
ordinary invented named temporary files and fake owned cases; they do not enter
production installed CLI case setup or execute the selected interpreter. The
fake owned case setup only creates a fresh child under the already owned
TemporaryDirectory so refused handoff cleanup can prove that child is gone.
Cover a valid before/after match, stale final bytes and a final bounded-read
failure, proving that no plan or capture escapes on failure and owned cleanup
runs once. Do not use runtime monkey patching.

### Installed plan test-source identities

The opening selected-source gate already computes a SHA-256 for each of its 17 bounded `_BoundSource` records, and the late selected-source gate performs another match against the selected Git tree before handoff. Reuse the three test-source hashes from the opening records when constructing the installed plan's appended test-source rows and existing ordered test-origin rows. Preserve the 14 context-derived source rows, role order, output sorting, and the legacy 20-role binder. Do not retain source bytes after binding and do not reread test-source files through `ROOT` while building these plan rows.

An inert default-identity control uses the existing `real_source_identities` path with a fake `ROOT` that only exposes three ordinary synthetic test paths. On the old rule those direct reads return controlled stale bytes while both bounded selected-source passes remain stable, producing stale test-source and test-origin digests in an otherwise handed-off plan. The corrected rule uses the already verified bound digests, yields both arrays from the selected source bytes, and makes no extra fake `ROOT.read_bytes()` calls.

Before the default `real_source_identities` projection adds test rows, require `selected_context.get("source_files")` to equal the sorted list of exactly 14 `{path, sha256}` rows derived from `CONTEXT_SOURCE_PATHS` and the opening bound digest map. A wrong digest, path, order, count, duplicate, missing row, or malformed shape refuses plan assembly under the existing owned-case cleanup exactly once. This guard applies to the default projection; the explicit injected `source_identity_provider` seam remains available to unrelated inert controls. It adds no source reads or roles and leaves context and raw command payload behavior unchanged.

### Separately callable installed context parser

Move the exact nested `parse_provider_context(raw, expected_run_id, label)` body to the pure package helper `_parse_installed_provider_context` and import that helper in the installed controller. Change only the two controller call sites. Preserve its `type(raw) is str` check, character-length then UTF-8 byte-length precedence and 4096-byte limits, `json.loads` behavior, exact error messages, insertion-order `compact_bytes` canonical text check, expected `run_id` check, and returned document. Keep default `_context` provenance and both existing call positions unchanged; do not add schema checks or alter source, context, argv, cleanup, or runtime behavior. The declaration-only control exposes the parser contract directly, and the AST-scoped runner compares its exact selected helper without importing the module. The pre-fix controller does not expose this new pure helper entry point; that is the RED contract, not a claim of a prior behavioral failure.

### Installed full-run context runtime pin

After the admitted full-run context passes the existing `source_revision` check, require its `runtime` value to equal the already validated `runtime_label` from the selected interpreter and profile pin. Perform this check before invoking any source-identity provider or assembling plan rows. Missing, non-text, or mismatched runtime values refuse through the existing owned-case cleanup exactly once. Existing command-context equality then carries the admitted runtime into all four train/resume contexts. Keep the guard limited to this runtime field; package, platform, schema, source, raw argv and plan validation remain unchanged.

### Installed full-run context format discriminator

After the admitted full-run context passes the existing `source_revision` and `runtime` checks, require its `format` value to equal the existing emitted discriminator `NN59-context-v1`. Perform this check before invoking any source-identity provider or assembling plan rows. Missing, non-text, or mismatched format values refuse through the existing owned-case cleanup exactly once. Existing command-context equality carries the admitted format into all four train/resume contexts. Keep this guard limited to the existing format discriminator; it does not add broader schema validation or change source, raw argv, plan, input-role, or cleanup behavior.

### Installed full-run context platform prefix

After the admitted full-run context passes the existing source revision, runtime, and format checks, require its `platform` to be ASCII text of at most 64 bytes, begin with the already validated interpreter probe platform plus `-`, and include a nonempty suffix. Perform this check before invoking a source identity provider or assembling plan rows. Missing, non-text, wrong-prefix, empty-suffix, non-ASCII, or over-limit values refuse through the existing owned-case cleanup exactly once. Preserve the admitted suffix and existing equality into all four command contexts; this does not assert that the suffix matches a separately probed machine architecture or add broader context schema checks.

### Installed full-run context packages container

After the admitted full-run context passes the existing source revision, runtime, format and platform checks, require `packages` to be a JSON list with 1 through 8 entries inclusive. Mirror only the existing CLI outer container/count rule; do not inspect package item shape, names, versions or contents. Perform the check before source identity projection or plan assembly, under the existing owned-case cleanup exactly once on refusal. Preserve accepted package entries in the admitted full-run and command contexts. Keep the existing compact context limit in force for size-edge controls.

### Installed full-run context package row keys

After the existing platform and packages-list type/count checks, require every package entry to be an exact object with the ordered keys `name`, `version`, using the existing lifecycle `_keys` validator. Do not validate item values, length, identity, sorting, duplicates or package contents in this slice. A malformed row at any position refuses before source identity projection and plan assembly under the existing owned-case cleanup exactly once. Keep the 4096-byte context bound unchanged, including the valid 4096-byte padded package-name control.

### Installed full-run context package version values

After validating every package entry's exact ordered `name`, `version` keys, make a separate pass over package versions. Each `version` must be an exact string, ASCII, and at most 32 UTF-8 bytes, matching the existing lifecycle rule; empty text is allowed. Reject a bad later row through the same bounded pass under existing owned-case cleanup exactly once. Do not validate names, package identity/order, or any additional item fields, and preserve the existing 4096-byte provider-context boundary.

### Installed full-run context package names

After the existing platform, package list, ordered row-key, and version passes, make a separate bounded pass over package names. Each name must be an exact string, nonempty, ASCII, and at most 48 UTF-8 bytes, with the narrow failure diagnostic `invalid package name`. This individual pass checks only the name value; it does not impose cross-row sorting, uniqueness, or package identity. Keep version validation ahead of name validation and preserve the existing 4096-byte provider-context boundary, including its 4097-byte refusal control.

### Installed package names sorted and unique

After all existing package row-key, version, and individual-name checks, in a separate final cross-row pass require names to be strictly ascending in the caller-supplied order using case-sensitive ASCII comparison. Adjacent names that are equal or descending refuse with the existing lifecycle diagnostic `packages must be sorted by unique name`; a nonadjacent duplicate is refused when that name fails the adjacent comparison. Do not normalize, reorder, or perform package identity checks. Preserve the prior value and individual-name checks before this cross-row pass.

### Installed controller case ownership before handoff

When the injected case factory returns a case, the controller owns its
lifecycle immediately. Save its cleanup callable before calling setup. Any
exception after factory return and before plan/capture handoff, including a
partially failing setup, context construction, source-identity provider, plan
assembly, or the final selected-input read, calls that cleanup exactly once.
If cleanup also raises, preserve the original failure and add only a
type-name note for the cleanup failure. A factory that raises before returning
a case creates no controller-owned case and receives no cleanup attempt. A
successful handoff keeps cleanup with the existing returned capture lifecycle.
These controls use fake owned cases and temporary children; they do not enter
production CLI case setup or execute a producer.

### Installed command context binding before handoff

The first provider context admitted to the installed plan must be a text JSON
document within the existing 4096-character and 4096-byte context limits, with
the exact `full-run` run ID and selected source revision. The input must be the
canonical compact JSON form accepted by the existing ordered context contract;
noncompact whitespace, alternate escaping, and reordered fields are refused.
For each of the four emitted train/resume command contexts, require a text JSON
document within the same limits whose parsed object, serialized with the
existing insertion-order `compact_bytes` helper, equals the admitted full-run
context with only `run_id` replaced by that command's intended run ID. This
comparison remains type- and key-order-sensitive. Refuse wrong run IDs and
drift in source revision, source inventory, runtime, package inventory,
platform, or any other context field before plan/capture handoff. Preserve each
accepted provider string byte-for-byte in its existing literal
`--context-json` argv position; do not serialize it again. A refusal uses the
already owned case cleanup exactly once. The comparison serialization does not
replace the raw provider string in argv. Inference command context and all
existing context/plan formats and limits stay unchanged. A compact synthetic
padding case may exercise the 4096-byte size boundary; it does not claim to
validate a platform value against the full CLI schema.

The test controller must derive the runtime record from the selected executable.
The controller host must be Linux; an unsupported host refuses before creating
the probe process, while pure installed-plan preflight remains available. On a
supported host it first resolves and hashes the executable bytes, records the
resolved path and mode, and invokes that exact path with a fixed argument
vector using no shell, an explicit minimal environment, no stdin, a fixed cwd,
and a short timeout.
The probe emits one bounded JSON record containing the interpreter name,
`sys.version_info`, `sys.implementation.cache_tag`, and `sys.platform`. The
controller accepts only the exact schema and canonical values, then derives
the profile runtime string and `tool.version`, ABI and platform from that
record. The selected profile's declared version remains an expectation: it must
equal the probe result, including the existing CPython3.13.17 / `cpython-313` /
`linux` installed-profile requirement. A caller label, test-process version,
wheel metadata, executable hash, or executable path alone does not establish
the selected interpreter's reported runtime.

The resolved executable path and SHA-256 must be the same for the probe and all
five profile commands. Re-read and compare its bytes and mode after the probe
and around every command; the resolved path string, mode and digest must all
remain identical. On Linux the probe runs in a new process session. The
controller drains each output stream under its byte cap and deadline, then
terminates the probe process group and reaps its child on timeout, excess
output, nonzero exit or invalid output. It waits briefly after TERM, sends KILL
to remaining same-group processes, and bounds the final group/child cleanup
wait. A cleanup timeout is a refusal. A process stuck in uninterruptible
kernel sleep or one that deliberately detaches may outlast that bound; this is
not a sandbox. Refuse on a symlink or non-regular target, changed path, bytes
or mode, nonzero probe exit, timeout, oversized or malformed output,
unexpected fields, wrong runtime, or disagreement with the selected profile
expectation. Regression controls use a real interpreter with a different
version and independent direct-runtime observation, plus malformed, oversized,
timeout-with-descendant, clean-group-no-signal, path-change and digest-change
controls. This is honest binding of a local test controller to one selected
executable, not attestation against a hostile executable or proof of an
authentic system runtime.

Primary command identity records have exact ordered keys `command_id, test_id,
purpose, argv, cwd, env`. Five primary IDs stay full/checkpoint/prefix/resume/infer.
Each binds the positive test ID and its unique stable purpose respectively
`train-full-run`, `train-checkpoint-137`, `train-prefix-137`,
`resume-resumed-run`, `infer-exact-asset-infer`. Selection is by `(test_id,purpose)`,
never historical index7. Every primary reference occurs once. Run paths are
`log_root/runs`; inference reads that full-run's exact accepted
`inference-input.json` (`test-neg-4/-4`, `test-pos-4/+4`) into one newly executed
`log_root/exact-asset-infer`. The existing test's ±3 probes and mutation/denial
commands are sidecars, never the admitted infer.

Expected argv is the complete selected executable, `-B`, `-I`, then the exact
tracked instrumenter file for full/prefix/resume/infer, or `-m`,
`scalar_affine_vm_experiment` for plain checkpoint. Follow with existing fixed
lifecycle arguments and literal context projections; train/resume append
`--dataset-file`, dataset path, `--config-file`, config path, `--graph-file`, graph
path in that order. Infer retains only its existing selectors and verified
inventory placeholder substitution. No extra/partial/duplicate/reordered token,
source bootstrap or fallback is admitted.

Environment has exact ordered keys `PATH, LC_ALL, NN59_TEST_STEP_LOG,
NN59_TEST_FORWARD_LOG, NN59_TEST_COMPILE_LOG, NN59_TEST_ORIGIN_LOG`, respectively
`/usr/bin:/bin`, `C.UTF-8`, and `log_root/{steps,forwards,compiles,origins}-<purpose>.json`.
Cwd is exactly installed.cwd. Expected bindings are constructed before execution;
observations record final argv/env/cwd after profile augmentation. Primary5
forbid every mutation environment flag. Only explicitly named negative sidecars
may set the existing mutation flags and must execute their intended VM oracle.

Each planned identity record is bounded at8192 bytes, at most32 argv tokens and
4096 bytes per token. This8192 cap excludes numeric step/compile/forward arrays.
Plan aggregate remains65536 bytes. Whole installed observation remains1MiB,
depth8/32 object fields/128-byte keys/4096-byte strings; existing step400/prefix137/
suffix263 and diagnostic list<=16 bounds still apply. Measure the whole canonical
plan/observation after adding installed fields and the actual exact-asset infer.
No oldv1 cap changes, truncation or omitted sources/traces are allowed.

Observation exact keys are `format, source_revision, source_files, tool,
test_origins, tests, commands, installed, events`. Tests are exactly the three
ordered `{id, outcome}` records, all pass. Consumed events have exact keys
`format, collected_tests, tests`, format`NN59-local-test-events-v1`; collected IDs
and executed `{id,outcome}` records must equal those three required tests. This
consumed crosscheck rejects contradictory outcome records; a coordinated lying
controller can still forge both. No unseen sidecar contents are thereby checked.

Installed observed commands have exact ordered keys `command_id, test_id,
purpose, argv, cwd, env, returncode, stdout, stderr, steps, compilations, forwards,
module_origins`. Their identities exactly match independently selected plans,
returncode is integer0 (never bool), status streams each<=4096 bytes. Instrumented
commands contain exactly seven sorted actual origins `{module,file,sha256}`:
`multi_directed_graph`, its `.multi_directed_graph` module, `neural_graph_vm`,
`neural_network`, `scalar_affine_vm_experiment`, its `.cli` and `.lifecycle`.
Each exact installed path and byte digest matches the corresponding selected
source inventory. Plain checkpoint correctly has zero origins, steps,
compilations and forwards; its separate artifact identity and plain/instrumented
checkpoint parity remain observed evidence, never fabricated process origins.

The pure entry consumes and checks the complete plan, observation, events,
primary5 numeric/origin records and five returned payload buffers/maps. It only
compares the independently selected artifact-manifest/qualification digests and
reference records: it does not consume, fetch, parse ZIPs, install, or inspect
external artifact/raw-ledger sidecars. Full4-wheel/13-source/metadata/RECORD/
installed-byte checks remain the separate existing artifact observer and
independent review. Changed packaged code requires a fresh app wheel/runtime;
providers reuse only exact source/metadata identities. Actual build-head versus
later test-head identities stay explicit. Hash-only references are not source
or backend attestation. Retain all actual3-test raw ledgers with stable IDs,
including mutations and ±3 probes, separately with lengths/digests.

Return the installed admission format and existing LOCAL false flags/E null,
matched inventory, raw observation digest and artifact-manifest identity. No
public producer, descriptor, E, release, export, Forme, source/SAT/native or
all-CWE result is added. CWE-20/22/73/400/703 applicability covers bounded closed
records, selected physical bindings, numeric/type/event contradictions and
failure paths. Existing no-follow/identity/CWE-59/367 tests retain their controlled
namespace limits. Existing19+4 Warrant models do not prove installed bindings.
Spec first, actual unsupported-format public-entry RED, independent Fraction and
VM controls, exact/one-over/property/fuzz/coverage and clean stopped independent
review precede acceptance; universal proof is not a prerequisite to LOCAL work.

The two new installed test classes are an explicit controller lane. If
`NN59_INSTALLED_PROFILE` is absent, ordinary checkout discovery reports those
classes as named skips and still executes all existing checkout tests. This is
not installed qualification. An explicitly present empty/invalid selection fails
setup, never silently falls back. Actual installed qualification supplies the
profile and requires every installed test and all three existing oracle bodies
to execute/pass; skipped required oracles, expected failures and unexpected
successes are not pass outcomes.

## NN59b: exact command trace cardinalities

The local captured-output observer and installed-output observer must require
the complete `(steps, compilations, forwards)` tuple for every command. Arrays
are evidence of expected work; an upper bound can accept a trace with a missing
operation even when output files remain unchanged. Check each exact container
type before reading its length, then compare length with this literal table:

| Command | Steps | Compilations | Forwards |
| --- | ---: | ---: | ---: |
| full | 400 | 4 | 10 |
| checkpoint | 0 | 0 | 0 |
| prefix | 137 | 0 | 0 |
| resume | 263 | 4 | 10 |
| infer | 0 | 1 | 2 |

These counts come from four scoring passes with one compilation each (four in
total), and forward groups of 4, 2, 2 and 2 (ten in total). Inference adds one
compilation and two forwards. The checkpoint command is a plain checkpoint read
and has no VM trace. The full and resumed traces cover the uninterrupted
400-step schedule; prefix and resume split it into 137 and 263 steps. Reject
missing or extra rows while preserving the existing earlier command-specific
step, checkpoint, inference, file and malformed-container diagnostics. Apply
exact cardinalities to source and installed observations without changing their
wire keys, caps or successful bytes.

Regression coverage calls `run_local_producer_output_check` once for each copy
of the frozen a70 fixture with an independently counting capture callback. The
untouched fixture is the positive control. A second copy removes its last
`full` forward row and must be accepted by the pre-fix implementation; after
repair the same input must raise the named `ContractError`. Expected counts are
literal test data justified by the scoring-pass schedule and checkpoint split,
not imported from implementation constants. Exercise plus/minus-one lengths
and wrong-container values independently for each trace field, including a
nonempty infer step list. Preserve fixture bytes and capture evidence. Installed
parity is checked by shared-guard review and the existing installed lane when
available; do not claim an unavailable installed run or coverage result.

This validates frozen local output observations only. It does not change the
VM, trainer, capture machinery, source admission, Warrant or release
qualification. Applicable CWE-20, CWE-400 and CWE-703 checks and gaps remain
recorded; local promotion flags stay false and admitted `E` stays null.

### Deterministic owned-capture fault controls (LOCAL #23761 amendment)

For deterministic identity interleavings during finish, the test-owned capture
owner may accept one optional private checkpoint callback. Constructor and root
preparation remain outside the seam. It is absent by default and must not
change ordinary capture bytes, public APIs, budgets, or lifecycle behavior.
Existing root-replacement controls remain separate from this callback and do
not require a checkpoint before root construction.
The callback receives exactly one fixed phase identifier string and no path,
descriptor, byte buffer, mutable owner, or filesystem service. The complete
allowed identifier set is `scan-directory-opened`,
`scan-directory-finished`, `verify-directory-opened`, `file-opened`,
`file-read`, `cleanup-directory-opened`, `cleanup-file-opened`,
`before-descriptor-close`, and `before-cleanup-entry`; identifiers may recur
once per corresponding operation. It must return exact `None`; any other
return is a lifecycle failure. A test closure may coordinate mutations only
within its already owned fixture tree. The callback is trusted, synchronous,
and unsandboxed; it cannot add authority to the immutable data-only retainer.

Invoke each checkpoint only during finish at its named boundary: after opening
a scanned directory and before checking its identity; after completing a
directory scan and before its final identity comparison; after opening a
directory for verification and before checking identity; after opening a
selected file and before its descriptor identity check; after a bounded file
read and before the post-read identity check; after opening a cleanup directory
or file and before its identity check; immediately before one owned descriptor
close; and immediately before each owned cleanup entry operation. Callback time
counts toward the existing cumulative 10-second lifecycle budget. Check the
monotonic budget before and after each callback, including when it raises.
Never retry a callback or operation. Stop invoking checkpoints on the first
callback failure. If a callback raises, that exception is primary among
callback failures; a simultaneous measured overrun is secondary. If it
returns, a measured overrun is primary over a non-`None` return, which is
recorded as a bounded secondary diagnostic; a non-`None` return without an
overrun is the primary callback failure. An original producer/oracle exception
always remains primary over callback and lifecycle failures.

Before exact retainer acknowledgment, a finish callback failure gives no
snapshot to the retainer and preserves the root. After acknowledgment, the
immutable acknowledged copy remains; a cleanup checkpoint failure reports the
actual failure, makes no second cleanup attempt, and does not claim the
physical root is intact, complete, or removed. At `before-descriptor-close`, a
test may raise a named synthetic close-boundary error; the owner must still
make one best-effort real close attempt for that descriptor and preserve the
error without retry. This exercises error precedence and descriptor-lifetime
handling, not an operating-system close failure. Keep actual race,
power-failure, preemption, and hostile-process claims out of scope. Independent
tests must compare exact returned snapshot bytes and ledger with test-owned
expected data, retain existing exact/one-over budget controls, and show that
callback-free behavior is unchanged.

### Installed plan external references before handoff

After the final ordinary-input identity check, matching handoff `(HEAD, tree)`
pair, and final 17-source match, validate the assembled installed plan's
`artifact_manifest_sha256` and `qualification_sha256` before returning the
plan/capture pair. Extract the existing two-reference validation from
`_installed_commands` into a small helper and call it at the same consumer
location and after the final selected-source match. Preserve the consumer's
existing order: validate `artifact_manifest_sha256` first, then
`qualification_sha256`; each must pass `_hash` and differ from 64 zeroes.
This checks digest shape and nonzero values only. It does not authenticate the
referenced artifacts, read them, or add probes. A refusal returns no plan or
capture and uses the existing owned-case cleanup path exactly once.

### Installed plan path data before handoff

After the final ordinary-input identity check, matching handoff `(HEAD, tree)`
pair, and final 17-source match, validate the five assembled installed plan
path fields `executable`, `cwd`, `site_root`, `instrumenter`, and `log_root`
before the existing external-reference digest checks and before returning the
plan/capture pair. Extract the existing exact `_installed_path` loop from
`_installed_commands` into a small helper and reuse it at the same consumer
location and after the final selected-source match. Preserve only the current
path-data rules: exact string, absolute POSIX form, nonempty components without
`.` or `..`, no backslash, and at most 4096 UTF-8 bytes. This adds no path
resolution, normalization, reading, or authority. A refusal returns no plan or
capture and uses the existing owned-case cleanup path exactly once.

### Installed plan input-file bindings before handoff

After existing installed path and external-reference checks, validate the
assembled installed plan's `input_files` with the exact current consumer rules:
an exact list of three ordered rows, each an exact ordered `{name, path}`
record, with names `dataset.jsonl`, `graph.json`, and `run-config.json` in that
order and each path passing the existing pure installed-path check. Extract
this validation into `_installed_inputs(binding)`, returning the validated
list; reuse it at the same consumer location and after the final selected-source
checks before plan/capture handoff. Add no I/O, normalization, or role change.
A refusal returns no plan/capture and uses the existing owned-case cleanup path.

### Installed plan tool record before handoff

After the final ordinary-input identity check, matching handoff `(HEAD, tree)`
pair, and final 17-source match, validate the assembled installed plan's tool
record before returning plan/capture. Extract the ordered existing checks for
installed paths, external references, and input files into `_installed_handoff`
and call them in the existing order, then call the unchanged `_tool` checker
on the plan's tool record. Preserve `_tool` exactly: its record shape, Python
name, text fields, and lowercase SHA-256 syntax remain the complete contract;
all-zero SHA-256 text remains accepted. This adds no authenticity claim,
digest-to-runtime correspondence, file reads, normalization, or execution. A
refusal returns no plan/capture through the existing owned-case cleanup.

### Installed plan command-argument bounds before handoff

Reuse the exact existing installed command argument bound for every already
constructed command row before plan/capture handoff: `argv` is a list with 1 to
32 entries; every entry is exact nonempty text at most 4096 UTF-8 bytes. Extract
this existing predicate into `_installed_argv(argv)` and keep its current
consumer call at the same point. After the installed handoff's existing path,
reference, input, and tool checks, apply the same helper to each constructed
command row's `argv`. This does not require argv equality, command identity,
row serialization limits, or any additional command rule. Preserve raw argv
and the existing cleanup behavior on refusal.

### Installed completed command-row identity cap before handoff

For each constructed installed command row, reuse the existing compact identity
cap exactly: `len(compact_bytes(row)) <= 8192`, with diagnostic
`installed command identity cap`. Extract this pure size check into the named
`_installed_command_identity_bound(row)` helper, keeping its consumer call at
the same point. In the installed handoff, first apply the existing argv bounds
to all rows, then apply this row-size check to all rows. This preserves argv
bounds as a distinct earlier pass and adds no command identity, serialization,
row-shape, or argv-equality rule. Rows over the cap refuse plan/capture return
through the existing owned cleanup path.

### Installed completed-plan total byte cap before handoff

Before plan/capture handoff, apply the same finite 65536-byte JSON byte/type
check and `output JSON byte/type cap` diagnostic used by `_output_parse` to the
compact serialized completed installed plan, after all command argv and
command-row identity bounds. Share the pure byte/type check with `_output_parse`,
leaving its existing early raw-input check at the same point and in the same
order. This check adds no schema, normalization, or execution; a refusal returns
no plan/capture through existing owned cleanup.

### Installed plan run-root binding before handoff

After the existing argv, command-row identity, and completed-plan byte bounds,
check constructed arguments against a shared pure `_installed_run_root(binding)`
expression equal to `installed.log_root + "/runs"`. Share fixed-position checks
through `_installed_run_root_bindings(rows, root)`. The first four command rows
must carry that value at their constructed `--run-root` value position
(accounting for the extra checkpoint module prefix); the infer row's
`--bundle-root` and `--input-file` values must use that root with the existing
`/full-run` and `/full-run/inference-input.json` suffixes. This compares only
the fixed constructed positions, adds no path access or normalization, and
preserves raw argv. A mismatch refuses plan/capture handoff through owned
cleanup.

### Installed completed source inventory before handoff

After the existing installed handoff gates, validate the completed
`plan["source_files"]` with the consumer's existing `_sources(rows, 17)` rule.
Reuse this pure validator without requiring exactly 17 rows from an injected
source-identity provider. This check adds no reads or role binding and preserves
the existing consumer validation. A malformed or oversized completed inventory
refuses plan/capture handoff through owned cleanup.

### Installed context-source membership before handoff

After the existing completed installed source-inventory validation, require every
context-declared source `{path, sha256}` to be present in that plan source
inventory with the same digest. Share this pure check as
`_output_context_sources(context_rows, sources)` between `_output_context` and
the installed handoff. Keep empty context declarations valid by vacuous
membership; this is not a full context validator or exact-coverage rule. Guard
malformed list, record keys, and non-text values through the existing bounded
`_need`/`_record` mechanisms, with mismatches reported as `planned context
sources`. This adds no file access, role binding, or authority.

### Installed test-origin record shape before handoff

After the existing context-source membership check, validate the completed
installed plan's `test_origins` as a list of no more than `len(TESTS) + 2`
records, using the existing `test origin cardinality` diagnostic. Share the
consumer's exact `{test_id, path, sha256}` row-shape loop as `_origin_records(rows)`;
the consumer retains its exact cardinality and full equality checks in their
existing order. This handoff check adds no value, path, digest, or authority
validation, and continues to allow fewer or empty injected origin rows.

### Bind installed test origins to the completed source inventory

After the installed test-origin record shape check, each origin's `path` and
`sha256` must be exact built-in strings matching a pair in the already
validated completed `source_files` inventory. Use plain equality only; this
adds no file access, test-ID check, exact-coverage or count rule, or digest
authentication. Refuse a path absent from the inventory or a digest that
differs for a listed path with `planned test origin sources`, preserving existing
handoff cleanup and all earlier checks.

### Bind complete installed test origins to prescribed roles

After the existing origin shape and source-membership checks, apply the
installed test-origin role binding only when exactly `len(TESTS) + 2` rows are
supplied. Their exact built-in string `test_id` and ordered `(test_id, path)`
pairs must equal the installed consumer's prescribed roles: one `TEST_PATH`
row for each test in `TESTS`, followed by `nn59-instrumented-cli` at
`INSTRUMENT_PATH` and `nn59-local-output-controller` at `CONTROLLER_PATH`.
Keep zero through four source-matching rows with opaque IDs valid. This adds
no I/O, authentication, or other validation; a mismatch uses
`planned test origin roles` and preserves existing cleanup. Share the pure
role mapping as `_output_test_roles` so consumer and handoff use the same
prescribed pairs.
