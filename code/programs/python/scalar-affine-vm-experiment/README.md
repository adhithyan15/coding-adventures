# Scalar-affine VM experiment

This program demonstrates one fixed, synthetic ADALINE-style threshold task
using the existing NN58 scalar training VM. The sign rule already solves
these rows; training demonstrates a reproducible VM lifecycle and says
nothing about real-world generalization or the need for learning.

The [NN59 contract](../../../specs/NN59-scalar-affine-vm-experiment.md)
fixes eight rows, four train rows in a repeated order, 100 epochs, learning
rate 0.01 and 400 VM updates. Score zero predicts `+1`; the train-majority
baseline breaks a class-count tie toward `-1`. Epoch-one online accuracy is
3/4, while separate frozen post-epoch accuracy is 4/4. Test fixtures and test
contexts are qualification data; they are not published model artifacts.

Run from a source checkout using Python 3.12 or newer. The CLI uses the
checkout's fixed graph, config and dataset paths. Dependency source directories
must be installed or present on `PYTHONPATH`. The manifest also declares exact
editable uv source bindings for these three tracked local projects, keeping
repository dependency policy distinct from third-party allowlist approval.
These bindings do not attest installation, confinement or public producer
qualification. Fresh source-revision labels must name the current commit;
existing contexts inventory Python source digests and package name/version,
not full manifest metadata bytes:


```sh
export PYTHONPATH=code/programs/python/scalar-affine-vm-experiment/src:code/packages/python/neural-graph-vm/src:code/packages/python/neural-network/src:code/packages/python/multi-directed-graph/src
export NN59_DEMO_ROOT="$(mktemp -d /tmp/nn59-demo.XXXXXX)"
export NN59_DEMO_ROOT="$(cd "$NN59_DEMO_ROOT" && pwd -P)"
export NN59_RUNS="$NN59_DEMO_ROOT/runs"
mkdir -m 700 "$NN59_RUNS"
```

The pinned directory adapter rejects symlinked path components. The example
creates its own temporary root and passes its physical path to the CLI; do not
apply this step to arbitrary caller-selected paths.

The caller supplies a compact context as one literal argument. Include source
revision, exact digests for the generator, every application Python file and
the local runtime dependency closure, Python/package versions and platform.
See `validate_context` and `tests/test_public_cli.py::_source_inventory` for
the closed schema. This caller-side example builds a real identity list from
the checkout; the application does not acquire these host services itself:

```sh
python3 - <<'PY' > "$NN59_DEMO_ROOT/nn59-context.json"
import hashlib, json, platform, subprocess, sys, tomllib
from pathlib import Path
app = Path('code/programs/python/scalar-affine-vm-experiment')
roots = [app, *(Path('code/packages/python') / name for name in
    ('neural-graph-vm', 'neural-network', 'multi-directed-graph'))]
paths = {Path('code/datasets/scalar-threshold-v1/generate.py')}
for root in roots:
    paths.update((root / 'src').rglob('*.py'))
packages = [tomllib.loads((root / 'pyproject.toml').read_text())['project'] for root in roots]
context = dict(format='NN59-context-v1', run_id='demo',
    source_revision=subprocess.check_output(['git', 'rev-parse', 'HEAD'], text=True).strip(),
    source_files=[dict(path=path.as_posix(), sha256=hashlib.sha256(path.read_bytes()).hexdigest())
        for path in sorted(paths)],
    runtime=f'Python {platform.python_version()}',
    packages=sorted([dict(name=p['name'], version=p['version']) for p in packages], key=lambda p:p['name']),
    platform=f'{sys.platform}-{platform.machine()}')
print(json.dumps(context, separators=(',', ':'), ensure_ascii=True), end='')
PY
python3 -m scalar_affine_vm_experiment train --run-root "$NN59_RUNS" --context-json "$(cat "$NN59_DEMO_ROOT/nn59-context.json")"
```

For an installed wheel, provide the three fixed task inputs explicitly on
both `train` and `resume`. These files remain caller-selected resources; the
wheel contains the program, not the checkout dataset/config/graph layout:

```sh
/path/to/runtime/bin/python -B -I -m scalar_affine_vm_experiment train \
  --run-root "$NN59_RUNS" --context-json "$CONTEXT" \
  --dataset-file /path/to/rows.jsonl \
  --config-file /path/to/run-config.json \
  --graph-file /path/to/graph.json
```

Supply all three selectors together, once each, with nonempty values. Each
binds one regular nonsymlink file, at most4096 bytes, through the existing
pinned-directory read adapter. Omitting all three preserves the checkout
paths. Schemas, fixed task and training are unchanged. Partial, repeated,
empty, oversized or malformed inputs refuse before output creation. An
explicit binding grants no sibling read, directory listing or write operation.
The infer flags are unchanged.

The test-only `InstalledCliProfile` injects a private interpreter with `-B -I`,
a neutral cwd, exact input paths and a whitelisted environment; it reuses the
three existing full lifecycle and wrong-target/update oracle bodies. Physical
commands retain their flags and isolation prefixes. These raw LOCAL captures
are separate from the unchanged output-v1 admission profile, which does not
admit this installed command shape. Installed artifact identity checks and the
source-built runtime's optional-module gaps remain separate obligations; no
resolver/native/platform or public producer qualification is implied.

Before its inert-capable runtime probe, the installed test controller checks
revision equality, then reads each of the three selected input files once
through the existing pinned regular-file reader with the existing 4096-byte
per-file bound. It derives each input's plan length and SHA-256 from those same
bytes. This is a narrow controller preflight, not a full source, context or
plan binding.

The local producer-output controller supplies context through the owned public
CLI test case for its four primary run IDs. The test case validates canonical
context bytes, exact run ID and source revision, and the existing 4096-byte
limit before invoking the CLI. Ordinary and installed test cases retain their
existing context defaults, and non-owned negative-sidecar IDs do not use the
local provider. This is test-controller behavior; it does not change the
application CLI or qualify producer output.

The local producer test controller retains one bounded data-only snapshot
after its public Fraction and output-admission oracles finish. It verifies and
acknowledges the owned fixture's plan, invocation ledger, returned records and
physical files before explicitly removing that root. A failed capture or
retainer leaves the root held without automatic cleanup or retry, and an
already acknowledged copy remains available if later cleanup fails. The
controller leaves an interrupted unfinished capture held without
acknowledging partial data. The
64 MiB, 1024-entry and 10-second budgets are measured acceptance limits, not
hard real-time or operating-system confinement guarantees. This is test-only
diagnostic retention; it adds no producer qualification, publication or
source-attestation status.

Its private deterministic checkpoint hook is absent by default and, when
supplied by these tests, receives only fixed phase names during `finish()`.
Tests use those checkpoints to exercise selected interleavings and error
precedence inside the owned fixture. They do not establish an operating-system
race proof or native preemption guarantee.

Context identities are supplied labels and digests, not independent source
attestation. The complete run creates ten bounded files in a new directory
and publishes `run_receipt.json` last. Existing IDs are refused before VM
updates. To stop at step 137, add `--checkpoint-at 137` to `train`, using a
fresh ID. To continue, supply a context with another fresh ID:

```sh
python3 -m scalar_affine_vm_experiment resume --run-root "$NN59_RUNS" --source-run-id demo-checkpoint --context-json "$NEW_CONTEXT"
```

Offline inference reads exactly `graph.json`, `vm-state.json`, and
`inventory.json` under the selected bundle directory, plus the selected input
file. Take the inventory digest from the completed receipt or release record:

```sh
python3 -m scalar_affine_vm_experiment infer --bundle-root "$NN59_RUNS/demo" --input-file "$NN59_RUNS/demo/inference-input.json" --output-root "$NN59_DEMO_ROOT/inference-new" --expected-inventory-sha256 "$INVENTORY_SHA256"
```

The output root must be new; its parent and the run root must already exist.
The inference command validates the original training graph and restored
state, maps parameters by ID and role, builds a fresh frozen graph and runs
the existing eight-op NN58 forward compiler/interpreter. Its forward module
identity is separate from original model provenance. It never calls the
training step for held-out rows or changes the original graph/state. The
legacy forward VM's `sum` arithmetic can differ in final binary64 bits from
training arithmetic; integration tests use an explicit 1e-12 numerical oracle
tolerance and require offline-path parity for the exercised values.

Publication uses one deterministic SHA-derived private stage and a pinned
0700 output directory. A successful no-replace same-directory hard link is
the commit point. Precommit failures leave no accepted receipt/result.
Postcommit alias-cleanup or output-stream failures retain success; a bounded
diagnostic and one private alias may remain. Accepted contents are never
mutated or deleted. Incomplete attempts are retained and cannot be reused.
Symlink ancestors are refused. Directory pinning survives parent replacement,
but identity-check then unlink cannot exclude a concurrent process with the
same authority: that mutation is outside the controlled-namespace assumption.
Unsupported native primitives fail closed. No power-fail durability or
cross-platform result is claimed.

The current filesystem adapter is POSIX-only. On Windows, train, resume, and
infer refuse before input reads, VM execution, or output creation because the
Python adapter does not provide the required pinned directory-relative
operations there. Windows BUILD runs the pure lifecycle/evaluator tests and a
fail-closed capability oracle; it does not qualify Windows filesystem safety
or runtime parity. The POSIX read, publisher, and end-to-end CLI oracles remain
mandatory on Linux and macOS. No pathname-based fallback is used.
Windows also runs the pure installed-plan preflight and zero-test refusal
controls. Their host bindings use absolute temporary paths, while serialized
identities use POSIX absolute paths for the declared Linux profile. Actual
installed-output capture requires the pinned Linux runtime and runs on Linux.
On unsupported hosts, validator mutations use a hash-pinned recorded capture
from source revision `a70f4e6`; its identity remains historical and it is not
current producer evidence.

`required_capabilities.json` declares exact per-invocation logical resources;
angle-bracket parameters are bound to selected IDs/roots/digest, not wildcard
filesystem grants. The private read binding has no write/list/widen operation,
and the owner-stage token exposes no general delete(path). These are manually
written application adapters. Generated Python consumer bindings, independent
whole-dependency effect analysis, OS confinement and signed enforcement are
explicit unsupported gaps. Capability tests exercise actual adapter denials
and mode reads; they do not fill those gaps.

From this package directory, the BUILD recipe runs all Python tests. For
local verification with pinned tools, the source-suite runner reads the
current commit ID directly from Git and supplies it to the local test
controller. If `NN59_LOCAL_SOURCE_REVISION` is already set, the runner requires
it to match that Git value. The ID names the checked-out commit; it does not
attest a dirty tree. Consumed source files are separately included by exact
working-byte hash, and the result remains local development evidence:

The local source-binding preflight additionally compares its fixed set of
source roles and paths with the current Git commit and tree before exposing a
plan. A selected file whose working bytes differ from its committed bytes is
refused. The observer uses bounded Git queries and attempts to stop and reap
its child and close both owned output pipes even when a query or selector
cleanup fails. These checks provide local consistency evidence; they do not
attest source provenance or guarantee hard process preemption.

```sh
PYTHONPATH=src:../../../../code/packages/python/neural-graph-vm/src:../../../../code/packages/python/neural-network/src:../../../../code/packages/python/multi-directed-graph/src python3 tests/run_tests.py
uv tool run --from ruff==0.17.7 ruff check src tests
PYTHONPATH=src:../../../../code/packages/python/neural-graph-vm/src:../../../../code/packages/python/neural-network/src:../../../../code/packages/python/multi-directed-graph/src NN59_LOCAL_SOURCE_REVISION="$(git rev-parse HEAD)" uv tool run --from coverage==7.10.7 coverage run --branch --source=scalar_affine_vm_experiment tests/run_tests.py
uv tool run --from coverage==7.10.7 coverage report -m
node tests/validate_warrant.mjs "$QUALIFIED_WARRANT_COMPILER_ENTRY"
node tests/test_warrant_admission.mjs "$QUALIFIED_WARRANT_COMPILER_ENTRY"
```

Warrant is a separate Node 22 development check, so Python BUILD adds no
undeclared Node dependency. The runner takes a compiler entry path explicitly
and never builds or writes inside the shared compiler artifact. Verify its
receipt/runtime/entry/implementation digests before use. Seed 590059 and 128
claim samples check a bounded integer partition/scheduler/threshold/affine
projection. Admission pins all19 identities and kinds (12 examples/seven claims),
strict verdicts and both evaluation budgets. The unique wrong-target model edit
must fail `known_negative_target` with an example mismatch, with other checks
passing; parser/import/evaluator failures cannot supply mutant credit. The
pure helper accepts injected parser/evaluator functions and performs no host I/O.
Black-box tests execute the actual CLI/evaluator on isolated temporary fixtures.
These are separate Node development checks; protected CI adoption is still open
in #21301. No production capability grant changes. This is not an OS sandbox
or a generated binding; Node-tool dependency effect analysis remains incomplete. This is abstract model evaluation,
not SAT, Python source binding, binary64 proof or production training evidence.
The Warrant projections do not model native filesystem handles or reparse
behavior; Windows fail-closed tests do not establish positive Windows
CWE-59/73/367 coverage.

| Evidence context | Exercised checks | Limit |
| --- | --- | --- |
| CWE-20 | Closed schemas, strict finite numeric kinds, source IDs, malformed UTF-8/JSON, graph roles, checkpoint prefix/cursor, inventory and inference mutations | Fixed formats and selected inputs |
| CWE-400 | Byte preflight, exact limits and one-over reads, generated output caps, 512 seeded malformed-byte cases | Local bounds, not resource-exhaustion safety |
| CWE-59/73/367 | POSIX no-follow ancestors, fixed names, independent read bindings, pinned-parent replacement and foreign stage controls | POSIX controlled namespace only; same-authority races excluded. Windows filesystem adapter is unsupported and gets no positive link/TOCTOU coverage. |
| CWE-703/754 | POSIX short/no-progress writes, close/readback/link failures, fstat orphans, postcommit cleanup and stream faults | POSIX native/fake failures; Windows only verifies fail-closed refusal; no power-fail guarantee |
| Numerical behavior | Fraction oracle, all 400 actual VM updates, fresh-process resume137, forward projection and wrong-update/weight/target controls | Binary64 tolerance, local CPU reference |

Additional reproducible budgets are seed 590021 for 1,000 cursor cases and
seed 590137 for 64 checkpoint/resume and changed-partition cases. Coverage
reports scope lifecycle lines/branches separately from the adapter and include
uncovered defensive branches; subprocess CLI execution is not automatically
counted by the in-process report. None of these checks establishes a class-wide
CWE absence, all-input proof, source attestation or public release qualification.
The dataset is CC0-1.0; program code is MIT. Public model distribution and the
Forme episode require the later merged-source and artifact delivery stage.

## Offline release descriptor envelope

`release_descriptor.build_release_descriptor` constructs deterministic descriptor
bytes from the ten named immutable byte payloads and explicit source/run/text/
evidence identities. `validate_release_descriptor(raw, files)` returns `None`
only when its bounded schema, asset digests and receipt/inventory identity
projection agree. Neither API performs I/O or mutates the supplied map.
This is not full run/metric/checkpoint validation, producer authentication or
release readiness: opaque invalid model payloads can satisfy this envelope.
The evidence URL is only a lexical repository/commit/path profile. HTTP, actual
merged-source qualification, publication/re-download and Forme remain absent.
The companion `release-descriptor.warrant` has a separate locally executed
four-result admission suite (seed590060/128), two named semantic controls and
a finite independent boundary grid. It remains unbound to Python;
it changes neither the existing exact19 model runner nor CI. Its integer
size/count projection is not SAT, source equivalence or general CWE proof.
CWE-20/22/400 obligations here cover bounded schema, fixed logical names and
resource-limit tests only; symlink/TOCTOU/host confinement are external gaps.

Run the separate release projection with an explicit qualified compiler entry:

```sh
node tests/validate_release_warrant.mjs "$QUALIFIED_WARRANT_COMPILER_ENTRY"
node --experimental-test-coverage --test-coverage-include='**/tests/release_warrant_admission.mjs' tests/test_release_warrant_admission.mjs "$QUALIFIED_WARRANT_COMPILER_ENTRY"
```

The primary nineteen-result suite retains seed590059/128 unchanged. The new
runner is not CI-adopted and adds no Node dependency to Python BUILD. Its
four integer-model results do not establish Python/source/resource/CWE proof;
SAT/typecheck, signed evidence, actual producer qualification and public delivery
remain incomplete. Development runner filesystem/import bindings are manual;
whole dependency effect analysis and host confinement remain unavailable.

## Local release-state capsule

`release_state.classify_local_release_state(descriptor_raw, run_files,
state_raw)` returns `"create"` or `"noop"` only for the NN59 spec's bounded
caller-supplied metadata capsule. It reuses descriptor envelope validation,
checks exact eleven-asset metadata including the descriptor's own digest,
and rejects collisions, unconfirmed flags, branch commitish and size coercion.
Asset-array order is irrelevant; object key order and compact encoding are fixed.
There is no filesystem/network/token/clock/process authority and no input mutation.
Neither result authenticates GitHub, qualifies a producer or authorizes release.
HTTP acquisition/pagination/404 handling, actual producer/source evidence,
publishing/re-download and Forme remain unimplemented. CWE-20/22/400 tests cover
only this bounded schema/logical-name/resource boundary; filesystem/TOCTOU,
class-wide safety and source/SAT proof remain separate. Existing nineteen- and
four-result Warrant suites are unchanged and do not model this state machine;
its model/source/SAT obligation remains incomplete.

## Read-only metadata protocol (local mocks only)

`release_read.read_release_state_capsule(tag, get=..., now=...)` uses explicit
GET/monotonic-clock capabilities and two bounded read fences. The optional
`release_read_http.anonymous_github_get` app binding accepts only fixed public
GitHub repository paths, disables redirects/proxy discovery, supplies fixed
headers, verifies TLS and never obtains credentials. Neither module is called
by the existing train/resume/infer CLI or BUILD. Transport exceptions propagate
as failure, never as absent resources. No live backend execution is qualified.

The body/JSON limits are not total TLS/header/DNS memory limits. Cooperative
clock checks and socket timeouts cannot prove hard wall-clock liveness for DNS,
stalled reads or native calls. Equal fences are not atomic/CAS/ABA protection.
Anonymous404 means observed public-view absence only, assuming separately
qualified origin/access; it cannot prove repository existence, permissions or
absence of hidden drafts. It is not permission to create a release. Only the
existing classifier compares the capsule to accepted local artifact bytes;
producer/source/authentication/publisher/download/Forme gates remain incomplete.

The new developer binding's net/DNS/time capability declarations, generated
bindings, effect analysis and confinement are not integrated into the existing
production FS-only manifest, which is unchanged. Live integration is blocked
on a separately reviewed scoped capability profile and backend qualification;
explicit Python callbacks/manual URL checks are not a sandbox. Existing19/4
Warrant suites do not model the network protocol; source/SAT/CWE proof remains
incomplete. Tests use fake transports/openers and mechanical envelopes only.

The blocked adopter contract is specified in
[NN59a](../../../specs/NN59a-release-read-capability-adopter.md) under
[#21360](https://github.com/adhithyan15/coding-adventures/issues/21360).
It defines future backend-identity/closure denials without granting authority
or implementing a qualification gate. Actual Python emitter/effect/DNS broker/
confinement support remains missing; #21007 is TypeScript-only related work.

The #21360 block applies to the optional application binding. Offline producer/
descriptor work and controller GitHub operations keep their separate acceptance
lanes and may advance independently; the exact eleven-asset contract is unchanged.

[NN59b](../../../specs/NN59b-offline-producer-qualification.md) under
[#21367](https://github.com/adhithyan15/coding-adventures/issues/21367) specifies
the future offline qualification/export driver around this existing producer.
It adds no runtime command or qualified export. Actual merged-source evidence,
committed evidence-before-release and public-byte delivery remain pending;
optional HTTP adoption does not block offline implementation.

## First offline driver unit (local admission only)

`producer_qualification.run_local_command_check(plan_raw, payloads, execute=...)`
checks one fixed NN59 command plan, explicit executor observations and a selected
mechanical ten-file inventory. Source/tool/origin records are supplied identities;
matching records or invoking a callback does not authenticate its execution, and
a callback can lie. This does not establish a complete loaded source closure.
The output is always `LOCAL_DEVELOPMENT`, with `publishable`,
`producer_qualified` and `descriptor_admitted` false and no evidence commit.
There is no evidence-E, descriptor, release or general command-registry mode.

The real existing CLI-oracle test and zero-test controller are separate local
observations; they do not qualify unrelated mechanical payloads. The next driver
integration must consume actual fixed CLI output bytes and check their receipt,
trace/oracle/resume/frozen-inference relationship before producer qualification.
Merged-source/protected-CI, committed E, delivery and Forme remain pending.
This unit adds no host authority or Warrant/source/SAT/general-CWE proof. Existing
nineteen-/four-result suites are unchanged and do not model this admission logic;
that model/source obligation stays incomplete. CWE-20/22/400 evidence here is
bounded record/logical-name/size rejection testing, not class-wide absence.

### Captured-output diagnostics stay local

`producer_qualification.run_local_producer_output_check(plan_raw, capture=...)`
accepts one explicitly supplied application controller. Its returned actual
full-run files, checkpoint137, resumed files, fresh inference bytes and bounded
observations are checked together. There is no spare payload-map argument. The
existing descriptor crosslinks, checkpoint restoration and frozen inference are
reused; observed400-step arithmetic, online/frozen metrics and137/263 continuity
are checked. This is a fixed NN59 observer, not a trainer or an export command.

### Invocation-owned VM operations

`TrainingRun`, `infer`, and the public CLI accept one frozen `VmOperations`
value for their compiler, training-step, and forward calls. The default value
keeps the existing VM functions. Tests can pass fresh recorder closures through
the same public call path; each invocation owns its event lists and mutation
options. The CLI does not replace imported VM functions, and its default
artifact bytes and process output are checked against the instrumented path.
This is local test instrumentation, not a new runtime service or producer
qualification.

Each captured command must now carry its exact expected step, compilation and
forward counts: full `(400, 4, 10)`, checkpoint `(0, 0, 0)`, prefix `(137, 0,
0)`, resume `(263, 4, 10)`, and infer `(0, 1, 2)`. Source and installed output
observations use the same completeness rule. Missing or extra trace rows are
refused before they can be mistaken for a complete run.

The new plan inventory permits17 selected sources:14 existing context sources
and the public test, instrumenter and newly executing test controller. The
context retains its16-record/4096-byte cap; the first command-only unit still
permits16 plan records. Oversize actual closures are refused, never truncated.
The new observation profile is at most1MiB, depth8 and4096-byte strings; existing
lifecycle/first-unit parser limits are unchanged. The test-side Fraction oracle
now exposes all400 pre-state/prediction/loss/post-state values independently.

Both admissions always return `LOCAL_DEVELOPMENT`, false producer/public/export
flags and no evidence commit. The controller can lie: matching records are not
honest backend, loaded-source attestation or public producer qualification.
Development controllers own their selected processes, environment, temporary
files and optional private evidence output; the pure core gains no ambient
services or new application grant. Generation/effect analysis, confinement,
new output-admission Warrant obligations, source/SAT/typecheck/general CWE proof,
platform parity, merged-source/protected CI, evidence E, eleven-asset export,
release roundtrip and Forme remain separate incomplete lanes. Existing19/4
bounded models are unchanged and do not prove the new observer.


## Local model CI adoption candidate

Issue #21301 wires the existing primary19 (seed590059) and separate release4
(seed590060), each128 samples, into the existing shared pinned compiler/model
job. Four named commands retain separate validators/admission suites, exact
program cwd/current-job compiler paths and independent required catalogue
registration. Ordinary Python/config/data changes are not abstract-model source
proof. This local candidate still needs independent review and fresh actual-main
promotion/protected CI; it does not qualify producer output, evidence E, release
bytes, public re-download or Forme. Existing functional BUILD has no Node dependency.


The separately versioned `NN59-local-installed-output-plan-v1` branch of
`run_local_producer_output_check` binds complete physical `-B -I` commands,
selected env/cwd and three input selectors. It reuses the original semantic
observer; old output-v1 stays strict and rejects these physical commands.
Primary records use stable test+purpose IDs, and admitted inference executes
on the captured ±4 input asset. The existing ±3 probes remain diagnostics.
The8192-byte command identity cap excludes traces; whole observation is1MiB.

Consumed events/origins/step/payload bytes are checked by the pure entry.
Artifact-manifest and qualification hashes only reference separate external
four-wheel/13-source/RECORD/installed-byte evidence; the core does not inspect
those sidecars or attest a controller. All result flags remain LOCAL false,
E null. No generated enforcement, source/SAT/general CWE/native/public claim
is added. Existing19+4 Warrant projections do not model this installed profile.
The installed test controller requires explicit `NN59_INSTALLED_PROFILE` JSON
and receives the same verified Git revision binding from the test runner.
An explicit runner revision takes precedence over the environment. The
installed profile must match that revision before runtime observation or
setup. The scoped tests exercise this order with an inert recorder.
The installed controller refuses before starting a subprocess on non-Linux
hosts, matching the installed profile's Linux pin; pure plan preflight remains
available on every host.
It resolves the selected executable and records its mode and SHA-256, then
probes that same absolute path with a fixed `-I -B -c` invocation, no shell,
five-second timeout, and bounded stdout/stderr. On Linux it starts a fresh
process session and terminates the probe process group after completion or
rejection, so ordinary same-group descendants do not leak. It waits a bounded
time after TERM, sends KILL to remaining group members, and fails closed if the
group or child does not stop within the cleanup bound. A kernel-stuck or
deliberately detached process can outlast this local cleanup; this is not a
sandbox. The probe reads the running CPython version, cache tag, platform, and `purelib`; the controller
checks the profile expectation and the installed lane's CPython 3.13.17,
`cpython-313`, Linux pin before creating a plan. It rechecks executable mode,
resolved path, and bytes before and after every installed command. This binds
the observed runtime fields and command path to the selected executable bytes.
Process-group cleanup does not contain an executable that deliberately
detaches children. The controller relies on the operating system and
executable's own runtime report; it does not attest interpreter provenance,
build inputs, or general source identity.
When `NN59_INSTALLED_PROFILE` is absent, only the new installed test classes are
reported as unselected skips; all checkout tests still run. That source-only
result does not qualify an installed artifact. An explicit invalid profile
fails setup. Qualified installed runs select the profile and require no skips.
Cheap `InstalledPlanPreflightTests` always run in ordinary source discovery:
controlled structural fixtures and seed590069 physical-plan/parser denials
require no private installed artifact. Those fixtures never produce an installed
admission result or claim execution. Full installed numeric/origin/event and
artifact qualification remains the explicit profile lane.
