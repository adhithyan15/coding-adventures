# CI: A conservative source view for the declared-package pilot

## Status and exact scope

Implemented locally as checkout inputs only. Independent review accepted a
same-commit local comparison at 889 and its separately completed negative
controls, as detailed below. Pinned hosted checkout and preserved native
workflow qualification remain pending; this evidence does not qualify a new
SDK execution or native retry. The contract governs only the
commands selected by `.github/workflows/kiln-declared-package.yml`; it does not
qualify the whole repository or a whole-Kiln `go test ./...` run. In particular,
broader `internal/policyfix` tests read excluded `code/kiln/legacy` policy data.

Read-only baselines inspected on 2026-12-12:

- Published output candidate: `8011486dec2da3e35f26e00cfd2da610598aee42`.
- Compiler candidate: `8893c38d07b86eb5a41e63aedff3b0101a3b996a`.
- Main/spec parent: `270a073790b73404b7c93518df48e0ad2c4e1d80`.

Implementation normally merged fresh main
`c83b124814f1cd474570becfd6f946cc5504f623` at
`2289b307ab18b95fe44652c43b6601584f581773`, preserving the approved specification
and main's current output-CAS workflow. Its tree
`844b3099c71bd7b6b03869fda8ce9b21fcab6b69` matched the canonical merge tree.
The compiler candidate was not imported to replace main's workflow. Local
evidence remains bound to exact 889, not this integration or future heads.

These are different source revisions, not comparison arms. The prior 45-second
checkout within one 131-second job motivates investigation only; it does not
establish savings, explain hours of runner queueing or discharge the broad
required-PR processing target.

## Checkout-only change and preserved authority

The implementation adds only this cone source view to the existing
checkout step, with `sparse-checkout-cone-mode: true` explicit:

```text
.github
code/programs/go/kiln
code/packages/go
code/packages/python/content_addressable_storage
code/scripts
code/specs
code/grammars/strace
```

Keep checkout pinned to
`actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1`, `fetch-depth: 1`
and `persist-credentials: false`. At that exact pin,
`src/git-source-provider.ts` sets `fetchOptions.filter = 'blob:none'` when a
sparse-checkout input is present and no explicit filter overrides it. This
implicit partial-fetch behavior is part of the change, even without a new
`filter` input. Cone mode invokes `git sparse-checkout set` through
`src/git-command-manager.ts`. Do not silently substitute another action,
filter, depth, ref, transport, checkout backend or credential policy.

Cone semantics include immediate files in the selected directories' ancestors
as well as every descendant of the seven roots. At the inspected refs these
include 13 ancestor-level files, such as root `.gitattributes`, `.gitignore`,
AGENTS/CLAUDE guidance and `code/packages/python/pyproject.toml`. Do not describe
the view as containing exclusively the seven recursive subtrees.

Preserve every other workflow field and command: event/path selectors,
job/check names, runner/timeout, permissions, concurrency, environment, action
pins, Go version, disabled caches and toolchain controls. Preserve all selected
Python tests, fixed-adapter test/coverage/vet, static CLI build, sysctl step,
pinned SDK download/digest validation, actual bitset build/mandatory tests,
recorded failing-test control, output transport/CAS recovery where present,
compiler experiment/raw-evidence verifier where present, and always-retained
artifacts. Keep shell/backend admission and native cleanup/publication policy
unchanged. No cache, Warrant, registry/hasher, migration or SDK authority is added.

Projection is an application checkout choice, not a sandbox. Git metadata and
the index still describe the full repository; Git objects may remain available
locally or through lazy fetching. This design does not attenuate Git authority,
prove complete reads, eliminate network access, make execution hermetic, or
authorize cache reuse. Do not add application behavior that silently expands
the cones or falls back to a full checkout when a dependency is missing.

## Source closure and identity obligations

The source inventory is derived from actual selected commands and production
readers, not a second maintained file registry:

- Read the exact Kiln `go.mod` and local replacement/dependency graph. At all
  three inspected refs the seven replacements resolve to directed-graph,
  grammar-tools, lexer, parser, state-machine, strace-lexer and strace-parser.
  Bitset is a separate selected package. The broad Go root contains all local
  package modules, including the reviewed action-key module/eighth replacement
  when that candidate integrates. This historical list is not a fixed limit.
- Preserve whole owned roots, including future tracked files. Use the exact
  revision's existing readers where present: `declared_package.py:ci_source_paths`
  discovers the complete CI `**/*.py` map at 801/889, while
  `cas_source_paths`/`component_source_paths` discover the selected CAS package's
  recursive Python map and required-capabilities input. Main270a has no
  `ci_source_paths`; there compare the entire owned CI physical Python map
  against that same commit's Git inventory. Apply this where-present rule to
  all version-specific helper references. Do not add a production reader or
  stage identity just for parity. Preserve exact relative names, membership,
  bytes and applicable modes; do not keep only imported helpers or bypass
  selected-source origin validation.
- Preserve bitset's captured recipe inputs and its complete `CHANGELOG.d`
  history. Reuse actual `capture`, `load_history`, replay, compact and BUILD
  rendering contracts. The generated native package remains outside checkout;
  a sparse source view must not change its generated inputs or description.
- Keep the fixed adapter source and compiler fixture JSON under Kiln testdata,
  all selected script/test files, committed generated grammar data and the
  conservative strace grammar source cone. Standard-library/tool binaries are
  provided by the unchanged admitted toolchain/SDK, not by missing repository
  subtrees.

For each qualification revision, verify the actual Go closure is materialized
inside the supported roots. A new dependency/read outside them requires an
explicit reviewed contract addition and requalification; do not hide it with
dynamic checkout expansion or change protected source-hasher ownership.

Existing stage identities include adapter/reducer/driver/executor bytes and,
at 801/889, complete CI/CAS component identities. Graph parity therefore needs
identical selected package/source facts, recipe, platform, tool/SDK facts and
executor facts. Compare within one revision; different revisions can correctly
produce different identities, including VCS-stamped executable changes. Reuse
existing canonical encoders and hashes without inventing another identity
format or normalizing mismatches.

## Matched disposable qualification before rollout

After exact contract approval, use separate disposable full and cone copies
of the SAME commit. Record source HEAD/tree, workflow blob, sparse patterns,
Git/Go/Python versions, commands and environment. Keep both copies clean with
identical VCS identity and matched toolchain, platform, flags and controlled
environment. Keep generated outputs outside checkout. Existing warehouses
are references and must not become the experimental copies.

Before materializing either copy, admit BOTH byte space and filesystem inode/
object-count capacity. Derive tracked file and distinct parent-directory
counts from the immutable tree for each arm; also budget Git clone metadata,
index/lock rewrites, evidence files/directories, Python temporary/cache files,
Go outputs and temporary files. Retain the estimates, safety reserves, sampled
available bytes/inodes, and overall/per-command deadlines. Reject insufficient
capacity before checkout. A capacity sample is not a global reservation:
parallel activity can consume resources afterward, so later setup can still
fail and must remain an honest failed/unqualified attempt.

Create evidence directories and reserve bounded stdout/stderr and failure/
result sinks BEFORE setup begins; do not depend on allocating their directory
entries only after a resource-intensive command returns. Keep enough byte and
inode reserve for bounded result retention. If a sink still fails, disclose
which command status or raw stream was not retained; never reconstruct a
precise exit code/stderr from another observation. Preserve available logs,
source/harness identities and failure/recovery facts. Recovery may remove only
known regenerable disposable materialization, preserving immutable source
objects, evidence and every existing warehouse. Do not retry or silently
rehydrate after a capacity failure without a new explicit decision.

The comparison must establish all of the following:

1. Compute expected path/blob/mode inventories from that commit's Git tree,
   including cone ancestor files. Verify physical materialization with exact
   bytes and relevant modes, not just index membership/skip-worktree bits.
   Retain observed paths and byte totals. Recheck after any merge/setup step.
2. Derive actual local Go module closure and verify every resolved module and
   selected source/data input exists in both arms. Run the unchanged fixed
   adapter `go test -count=1 -cover ./testdata/declared-package-tool` and
   `go vet ./testdata/declared-package-tool`, then the unchanged static CLI
   build command from the same module directory with CGO disabled.
3. Require the identity of EACH selected Python test file and a nonzero
   expected per-file test inventory before invoking discover. Compare actual
   test IDs, counts, outcomes and existing skip policy between arms. Python
   `unittest discover` can exit zero after running zero tests; exit status
   alone is insufficient. Historical inventories are main270a=51 declared
   tests, 801=60 declared+19 outputs, 889=those79+16 context+18 probe tests.
   These figures describe those exact source revisions; derive and bind the
   final revision's selected inventory rather than silently freezing a roster.
   Use fresh Python processes per view and prefer each unchanged workflow
   command. Instrumented inventory/identity sidecars are separate evidence;
   `-I`, `-B`, replacement test runners or environment changes must not silently
   count as exact parity with the workflow's ordinary discover commands.
4. Compare actual bitset selected files/history, replayed state, compact bytes
   and generated BUILD bytes. Compare complete owned CI/CAS helper maps,
   capabilities and existing canonical source-component identities where
   that revision provides them; otherwise compare the owned physical maps
   against that commit's Git inventory without inventing component identities. Compare
   graph stage/action bytes with explicitly identical tool, executor and SDK
   facts. Controlled existing facts/fixtures suffice for this comparison;
   do not rerun SDK extraction/compilation or native workloads just to obtain
   them. This is identity/materialization parity, not proof those facts were
   freshly produced by a new native execution.
5. Optionally compare the exact trimmed CLI bytes from both clean builds with
   identical tool/env/VCS state. If bytes differ, retain and explain the raw
   difference; never strip metadata, normalize bytes or silently accept a new
   executor identity to force equality. This optional check is distinct from
   the mandatory source/graph comparison with fixed identical executor facts.
6. Exercise bounded omission/mutation controls in disposable copies: remove a
   selected test file, a required local module/input, a CI helper, a CAS helper
   or capability manifest, and a selected bitset/history fact. The comparison
   harness must reject every omission, including the zero-test discover case.
   A changed helper byte/mode must also invalidate parity. Do not mutate the
   production reader, weaken assertions or claim all unchanged commands fail
   by themselves for absent inputs.

Keep the qualification harness bounded to this workflow and its real readers;
do not create a generic workflow framework, dependency registry or new hash
framework. Local shared-object copies qualify only materialization and the
observed commands. They cannot qualify the pinned hosted partial fetch,
lazy-object/network behavior, Git authority confinement or checkout speed.

## Measurements, hosted acceptance and limitations

The independently assessed local evidence combines two separately retained
runs, rather than rewriting the original handler failure as a successful run:

- Attempt 04 used immutable 889 with reviewed V4 harness SHA-256
  `c669eea094ab01fb6fcb332ecdc89a4fbe2252e0b612ff4b43ef5067ecc06ca8`.
  Both observed file/directory sets and every expected byte/mode matched:
  full 411,961 files/28,709 directories/1,540,605,703 logical bytes; cone
  15,559 files/1,859 directories/164,578,492 bytes. Each view ran all 113 selected
  tests with identical IDs/outcomes and no skips, using the ordinary commands;
  fixed-adapter test/vet and static CLI builds passed. CLI bytes were exactly
  equal, SHA-256 `282fcfdc99783d237974afa9bdfc0d4704e4617b059059d49a6cc34062a639d6`.
- Actual seven-module closure, ten CI Python sources, six CAS/capability facts,
  five bitset inputs/one history, replay/compact, plan/controlled prepared BUILD
  and graph identities matched. Graph tool/SDK facts were explicitly controlled
  equal arguments, not evidence of SDK extraction or execution. The extra-path
  control was rejected. Attempt 04 then stopped when its missing-test probe
  returned exit 5 with `Ran 0 tests`/`NO TESTS RAN`, contrary to that harness's
  zero-exit assumption. Its failure record remains intact; remaining controls
  were not silently continued in that run.
- A separately approved negative-only continuation, SHA-256
  `e99e6c007e94fff9a27bfccf1c71af92ea3be669bcf6cc2aebf1a0208927d84b`,
  bound 22 exact retained positive artifact hashes with manifest SHA-256
  `f6e8042460076824909fbd865bb272a3c70fe7dbb35a60d5aed7aa86d932e9d2`.
  All seven omissions produced their exact `FILE_MISSING` path diagnostics;
  same-size byte and mode changes produced `SHA256_MISMATCH`/`MODE_MISMATCH`.
  The ordinary zero-test probe's exit 5 was observational negative data, not
  positive success; the independent inventory guard rejected the absent file.
  Every mutation was restored. Both retained views were verified at clean 889,
  with 36 baseline file/mode/hash facts and complete owned CI/CAS membership
  before/after; all 22 original artifact hashes remained unchanged.

The continuation report SHA-256 is
`48ba25c3c739dfbe684876646723f57abee045811237ec5743cd4c15481a685a`.
Local raw evidence is retained under `native-source-projection-889-04` and
`native-source-projection-889-controls-01` in the delivery artifacts. No clones,
positive test suites/builds, SDK/compiler experiment or native sandbox were
rerun by the continuation. These results establish only the observed local
same-commit materialization/selected-command/source parity and controls;
current implementation heads and pinned hosted partial-fetch behavior still
require qualification. They establish no processing/transfer speedup, complete
reads, Git authority attenuation or cache eligibility.
The disposable source copies were subsequently reclaimed after clean 889 and
published-source retention checks; all 22 bound artifacts remain. Their cleanup
receipt is `native-source-projection-889-controls-01/disposable-cleanup.json`;
cleanup did not rerun or extend the proof.

Read-only Git blob accounting, including the 13 cone ancestor files:

| Revision | Full blobs / logical bytes | Cone blobs / logical bytes |
| --- | ---: | ---: |
| 801 | 411,940 / 1,540,445,593 | 15,545 / 164,424,632 |
| 889 | 411,961 / 1,540,605,703 | 15,559 / 164,578,492 |
| main270a | 411,945 / 1,540,517,702 | 15,545 / 164,387,219 |

No selected symlink/gitlink entries occurred at those refs. These logical
tracked-byte figures exclude Git objects/metadata, transfer compression,
filesystem overhead, toolchains and generated outputs. They are not transfer,
disk-allocation or latency savings. The large specs root remains deliberately
conservative; shrinking it is a separate future contract.

The initial authorized 889 comparison attempt failed during full-copy setup:
the shared filesystem reached zero free inodes despite available byte space.
No cone materialization, selected tests, builds, source/graph comparisons or
omission controls ran. Available admission/inventory/clone logs and recovery
facts are retained under the local `native-source-projection-889-01` evidence
directory. Its precise Git checkout exit/stderr were not retained because
creating their sinks also failed; they remain unknown. The executed private
harness additionally contains an unexecuted `_core.py` omission-target typo;
889 actually has `core.py`. Preserve that original harness and failure record;
correct and statically review a separate revision before any separately
authorized retry. Neither correction nor resource recovery qualifies parity.

The current exact-source local static-tool test remains failed qualification:
both the new fixture and unchanged published 801 tool case failed setup. A
separate stderr-only modified-source diagnostic exposed private tools-root
`ro-root` setup `operation not permitted`; a namespace-only probe succeeded.
Preserve that distinction. Do not retry or weaken setup for this projection
experiment, or call local shell/unit/build parity new native runtime proof.

Rollout acceptance still requires the pinned hosted checkout on the exact
reviewed head/tested merge and every preserved selected workflow step,
including positive and failing-test native controls, verified output/CAS
recovery and compiler evidence when selected. Retain actual run/attempt/job,
checkout identity and logs, complete test inventory and native evidence.
Observe checkout processing and runner queue separately if measuring latency;
one pair cannot establish broad causal speedup or the under-600-second goal.
Unavailable or failed hosted evidence remains pending/failed, never a passed
step inferred from local parity. No hosted run, push or CI mutation is
authorized by this local evidence checkpoint.

Ownership remains with the Kiln delivery loop [#20784](https://github.com/adhithyan15/coding-adventures/issues/20784).
Protected plan/cache boundary [#20851](https://github.com/adhithyan15/coding-adventures/issues/20851)
and all-host package migration [#20790](https://github.com/adhithyan15/coding-adventures/issues/20790)
are unchanged. The inspected CODEOWNERS has no matching pilot workflow/spec
entry; protected release/Warrant sources stay untouched. Pinned action source:
[fetch filter selection](https://github.com/actions/checkout/blob/3d3c42e5aac5ba805825da76410c181273ba90b1/src/git-source-provider.ts)
and [cone command](https://github.com/actions/checkout/blob/3d3c42e5aac5ba805825da76410c181273ba90b1/src/git-command-manager.ts).
