# BVMS-58 — macOS BLE write completion and error precedence

## Status and scope

This document is a design proposal for `board-vm-bluetooth`. No implementation
change is authorized until root and Astra review this spec. It addresses an
observed source ordering defect in the macOS CoreBluetooth write-completion
path. It does not change BLE deadline values or arithmetic (BVMS-52), UUID
validation or selection rules (BVMS-59), notification admission and buffering
(BVMS-50), or callback ownership and ABI requirements (BVMS-53).

The proposal preserves the public Rust API and error variants. It does not
claim behavior of a physical peripheral, CoreBluetooth's internal write queue,
delivery timing, or radio failures beyond a synthetic native callback. The
no-radio runner has not yet been executed on macOS.

## Source finding

`MacosCoreBluetoothBleLink::write_characteristic` sets
`pending_write = true`, sends `writeValue:forCharacteristic:type:`, and waits
with the ready predicate `!pending_write`. In
`peripheral_did_write_value`, a selected callback with a non-nil `NSError`
records `error_message`, then clears `pending_write`. In `wait_until_io`, the
current status order is notification terminal error, ready predicate, then the
one-shot `error_message` check.

For a failed write completion, clearing `pending_write` makes the link ready
before the waiter checks the callback error. The write therefore returns
success and leaves the error to be consumed by a later I/O operation. This
misattributes a failed write and can report a successful command that
CoreBluetooth explicitly failed.

## Write-flight identity and state

CoreBluetooth's registered `peripheral:didWriteValueForCharacteristic:error:`
selector reports a peripheral, characteristic, and optional error; it carries
no write-operation token. Assign a monotonically increasing, checked local
`WriteFlightId` to each accepted `writeValue` send and allow only one live
flight per link. The callback associates with the sole active flight only
after the currently selected peripheral and write characteristic match.
Never wrap or reuse a flight ID within a link; if the checked counter cannot
advance, refuse the write with the existing `BluetoothTransportError::Link`
before sending it.

Model a flight with these states:

| State | Meaning | Next write allowed? |
|---|---|---|
| `Idle` | No native write is outstanding | Yes |
| `Waiting(id)` | A caller is waiting for this send's completion | No |
| `Abandoned(id)` | The caller returned before CoreBluetooth completed the send | No |
| `Completed(id, result)` | One matching callback completed a waiting flight; its writer has not consumed the result | No |

The per-link flight ledger must be outside `RefCell<CoreBluetoothState>` (for
example, a private `Cell` owned beside it in `CallbackState`). A waiter must
record `Abandoned(id)` even when the main state borrow is temporarily
conflicted. Do not attempt a second borrow and silently leave an ownerless
`Completed` result. The ledger contains only copyable flight state/result; it
does not expose a public API or make the link sendable.

The callback must claim the current flight before any optional foreign
diagnostic call so nested duplicate callbacks cannot complete the same flight
twice. Prefer not to call `NSError.localizedDescription` in this path: the
public transport API maps write failure to `BluetoothTransportError::Link`,
and the current internal description is discarded by that mapping. A typed
`Success`/`Failure` outcome avoids unnecessary foreign reentry and preserves
the actual information exposed to callers. If a future implementation retains
private diagnostics, it must hold no Rust state borrow over the getter, retain
the callback receiver as required by BVMS-53, and revalidate registration,
selected identities, and the same flight ID before committing.

## Contract

1. **Validate before admission.** Before retaining selected objects or creating
   `NSData`, refuse a mismatched write UUID, sticky notification overflow, a
   previously latched non-write callback error, or a non-idle write flight.
   Consume a pre-existing one-shot non-write callback error and return `Link`
   before any native send; do not let a later write claim that earlier error.
   Snapshot the registered state, selected peripheral, and write characteristic
   under a short borrow. After every retain/allocation/foreign call that can
   reenter, revalidate registration, both selected object identities, the
   error/overflow state, and that the flight slot remains idle. On refusal,
   release every local +1; do not leave a reserved-but-unsent flight. If state
   reservation fails, release the retained peripheral, characteristic, and
   data before returning `Link`.
2. **Reserve immediately before sending.** With no Rust borrow live across
   `writeValue:forCharacteristic:type:`, allocate the next checked flight ID
   and install `Waiting(id)` in one short state operation immediately before
   the native send. A synchronous delegate callback during that send completes
   this same flight. The public `write_characteristic` waits only for this ID.
3. **Treat callback completion as a result, not just readiness.** A matching
   registered callback with `error == NIL` completes the sole active flight
   successfully. A matching callback with a non-nil error completes it with
   failure. Both settle the active flight; failure must never become success
   merely because the pending marker was cleared. The error detail is not
   exposed; a failure maps to `BluetoothTransportError::Link`, then to
   `TransportError::Io`. Do not add a public enum variant or change trait
   signatures.
4. **Check callback identity first.** Wrong peripheral, wrong characteristic,
   no registered state, and no active flight are ignored before any error
   processing. They do not settle a flight or write to the generic
   `error_message` slot. A completed flight can be settled only once; later
   callbacks observed while the flight is idle are ignored.
5. **Keep write errors with their writer.** Store the completion outcome under
   its `WriteFlightId`. The waiting writer consumes exactly its own outcome:
   success returns `Ok(())`; failure returns `Link`. A write failure must not
   become a generic one-shot error that a later read or write consumes. If the
   writer has already abandoned the flight, discard the eventual success or
   error and clear that old flight without affecting later operations.
6. **Preserve status precedence.** During the write wait, a callback-state
   borrow conflict returns `Link` first. Sticky notification queue overflow
   remains next and returns its stored terminal error (`FrameTooLarge`), even
   if the write callback is ready or failed. A matching write failure returns
   `Link` before any ready predicate. General callback errors retain their
   existing first-error-wins, one-shot custody and are checked before
   readiness. Only a successful completion for the waiting ID returns
   `Ok(())`; otherwise the loop remains pending.
7. **Define every wait exit.** If a waiter exits without consuming a matching
   completion because of deadline, run-loop/pump error, borrow conflict,
   terminal notification overflow, or a general callback error, change the
   still-registered flight from `Waiting(id)` to `Abandoned(id)` before
   returning. On the borrow-conflict path, update the out-of-band flight ledger
   without trying to borrow `CoreBluetoothState` again. If a higher-priority
   error wins after a completion was recorded, discard that matching
   `Completed(id, result)` instead of leaking it to a later operation. On
   registration detachment, do not mutate detached state; teardown invalidates
   the entire flight with the registration. Keep an abandoned flight occupied
   so a later write cannot overtake it. A late matching success or failure
   drains the abandoned flight and discards its result. If no callback arrives,
   the link cannot send another write until it is dropped. The deadline value
   and when it expires remain BVMS-52 concerns.
8. **Do not misclassify disconnect as write completion.** A selected
   `didDisconnectPeripheral` callback, whether its `NSError` is nil or
   non-nil, is not a write-completion token. It must not mark the write
   successful or permit a later write to reuse the flight while the original
   completion could still arrive. Existing disconnect error mapping and
   deadline behavior remain unchanged; the write waiter abandons on its normal
   existing exit. Drop/cancellation clears the delegate registration and
   invalidates the entire old flight. Reopening constructs a fresh state and
   registration; old callbacks through the old delegate see a cleared `_state`
   and cannot touch the new state.

The selector contains no operation ID. The single-flight rule prevents a new
write from overlapping a callback that has not yet settled the previous write.
It cannot distinguish a duplicate old callback delivered after a later write
has begun, nor a stale callback that CoreBluetooth routes through a new
delegate with the same peripheral/characteristic identities. Do not claim
arbitrary duplicate or cross-registration callback correlation. The contract
assumes CoreBluetooth delivers at most one completion callback for each
with-response write through the live registration that submitted it.

## Evidence required before implementation

### Platform-independent production helper

Factor the flight-state transitions into a small private helper used by the
CoreBluetooth adapter. Linux tests must exercise that same helper for:

- checked ID allocation, one active flight, and refusal to begin a second;
- success and failure completion for the current waiting ID, consumed only by
  that ID's writer;
- timeout/abort changing `Waiting` to `Abandoned`, rejection of a second send,
  and late success/error draining without leaking into reads or new writes;
- a live `CoreBluetoothState` borrow at waiter exit still recording the
  ID-specific abandonment in the out-of-band ledger, followed by a late
  callback that drains it rather than stranding a completed result with no
  waiting owner;
- mismatched/stale completion being ignored, completion being claimed once,
  and fresh registration state starting with no old flight; and
- borrow-conflict, sticky queue overflow, callback error, successful
  completion, ready, and pending precedence.

These tests establish the bounded Rust flight/precedence model only; they do
not exercise Objective-C dispatch or prove CoreBluetooth ordering.

### Source-bound no-radio controls

The opt-in `macos-no-radio-tests` runner must invoke the actual registered
`peripheral:didWriteValueForCharacteristic:error:` IMP and exercise the
production write path with synthetic Objective-C objects. It must not create
a `CBCentralManager`, scan, connect, or access physical Bluetooth hardware.

- A synthetic `writeValue:forCharacteristic:type:` send dispatches a matching
  successful callback and the public write returns `Ok(())`.
- A synthetic failed completion uses a non-nil `NSError` and the public write
  returns exactly `BluetoothTransportError::Link`, not success. A hostile
  `localizedDescription` test method records that the write path does not call
  it when private error detail is not used.
- Drive abandonment through the actual public path, not a pre-seeded
  `Abandoned` fixture: a synthetic with-response send counts A once and
  suppresses completion; use the existing test timeout fixture with `io_ms = 0`
  (`Deadline::expired` is inclusive) so A returns `Link` immediately without
  sleeping. Then B must return `Link` without a second native send. Deliver A's
  late success and failure in separate fixtures; each drains A without
  surfacing its result to later read/write calls, after which a fresh write
  succeeds. Mutating the real waiter's `Waiting(id) -> Abandoned(id)` exit
  transition must make this named sequence fail.
- Wrong-peripheral, wrong-characteristic, detached, no-flight, and already
  completed callbacks are ignored and do not settle a current flight.
- A pre-existing non-write `error_message` is consumed by the attempted write
  before `writeValue` is sent; assert the send counter remains zero.
- Dispatch selected disconnect callbacks with nil and non-nil `NSError` while
  a flight is pending; neither is treated as a write completion. Drop clears
  the old registration before cancellation, and an old delegate selector after
  Drop cannot change any reopened link state.
- Use a completion selector dispatch that reenters while the original send is
  on the stack; assert no borrow conflict, double completion, or false success.
- Keep sticky queue overflow ahead of write completion; a terminal queue error
  wins even if the synthetic completion is ready.
- Apply separate source mutants in owned copies: ready-before-write-error,
  dropping the callback failure, allowing a new send while A is abandoned, and
  removing identity/flight guards, or removing waiter-exit abandonment. Each
  named no-radio or shared-helper control must reject its corresponding
  mutation. A mutation restored in the candidate checkout is not valid
  evidence.

The synthetic selector suite can execute only on macOS. Apple cross-compilation
and Linux tests are supporting evidence, not a substitute for running the
registered Objective-C methods in the native no-radio harness. Do not claim
physical BLE behavior or a deadline bound from these tests.

#### Portable fixture path and metadata checks

The Go build-tool fixtures may compare two Windows spellings of one ordinary
repository root when os.SameFile confirms they name the same directory.
Validate every component from the filesystem anchor and keep junction,
symlink, and reparse-point refusals. Capture the root's opened-handle identity
before the optional-input snapshot, verify it again after snapshot and hashing,
and refuse if it changed.

A permission-mode mutation fixture must verify that the selected native
read-only transition is observable in os.FileInfo before claiming that the
hash boundary caught it. Restore writability before temporary-directory
cleanup. Cargo configuration inventories compare exact cwd-relative POSIX
names and digests, preserve missing-file detection, and continue rejecting
unapproved ancestor and private-home configs.

### Persistent macOS waiter mutation gate

The public-waiter timeout control and its unique source mutant are required
gates, not a one-off manual experiment. The repository `BUILD` command must
invoke a checked-in controller that runs this control on a macOS host and
emits a machine-readable receipt. A non-macOS invocation must report an
explicit skip; it is not evidence that the native control passed.

The retained CI failure for this gate was a full-workspace offline metadata
query that stopped before JSON because `adler2 v2.0.1` was absent from the
registry cache ([issue #20924](https://github.com/adhithyan15/coding-adventures/issues/20924)).
That is not evidence of a BLE source or selected-graph failure.
This gate must resolve the selected graph without priming or fetching unrelated
workspace registry packages. Keep the previous bounded supervisor, source
hashes, checkout-status snapshots, source manifests, and per-command receipts;
the metadata phases below replace the online full-workspace warm query and
unlocked copy-lock normalization.

#### Hermetic command and source custody

Before loading the bounded supervisor, admit its exact source bytes from the
pinned candidate commit: verify the Git blob ID, regular-file mode, and
expected SHA-256, then execute that same in-memory byte array (or an immutable
copy). Missing or stale admission must fail before loading the supervisor;
never import it through `PATH` or reread a mutable checkout path after
admission. A focused control must mutate or redirect the source pathname after
admission and prove that the admitted bytes are still the ones executed.
Construct separate role-specific child environments at the actual subprocess
launch points for Git, toolchain identification, Cargo metadata/build, and
native executable runs. Record only the approved keys and values for each
child, never a dump of the ambient environment. Strip ambient `RUST*`,
`CARGO_BUILD*`, Cargo wrapper/config overrides, compiler/linker flags, loader
variables, Git redirect/config variables, and profile overrides. Explicitly
set the pinned `RUSTC`, private `CARGO_HOME`, `CARGO_NET_OFFLINE=true`, owned
working directory, target directory, and fixed Cargo profile used by CI
(including the line-tables-only debug profile). Do not let `CARGO_PROFILE_*`
or default target selection silently alter compilation.

Pin the installed Cargo and rustc executable paths, versions, and SHA-256
hashes, then derive the host by invoking that exact rustc in the same clean
toolchain environment used for Cargo. Pin and hash the Git executable and
record its version. On Apple hosts, use a controlled PATH containing the
selected Xcode command-line tools, validate and record the required
`DEVELOPER_DIR` and `SDKROOT` values, and make Cargo use the approved linker
toolchain. Every phase must inspect the actual ancestor Cargo configuration
files and Cargo-home configuration that Cargo could load. Copy and hash only
the applicable approved config inputs, or pass an explicit pinned config when
owned working-directory discovery would otherwise differ; reject unreviewed
config sources and config drift between metadata, build, and execution.
`--offline` and an empty Cargo home establish Cargo resolver behavior only;
they do not prove the process made no operating-system network syscall.

Pin one candidate Git commit before reading source. Invoke the pinned Git
binary with a sanitized Git environment and obtain source bytes, modes, and
membership from that commit's Git objects, not from mutable working-tree
paths. Materialize only the exact regular tracked blobs in the declared
closure, preserving and recording their modes, sizes, paths, object IDs, and
SHA-256 hashes; reject symlinks, submodules, redirects, and untracked build
inputs. Verify the candidate checkout status and declared inputs before and
after materialization. The admitted supervisor bytes and this source manifest
are durable inputs to each phase. The only permitted
projection edits are the single enumerated workspace-members rewrite and
selected canonical lock-record projection; the only later source edit is the
one explicit mutant.

Write a durable input manifest before any metadata or build command. It must
identify the exact candidate commit, source blob membership/modes/hashes,
manifest and lock hashes, Cargo configs, pinned executables and toolchain
context, role-specific environment, command argv/cwd, and owned receipt/target
roots. Preserve source projections, canonical and projected lock/manifests,
executables, raw stdout/stderr, and process receipts after temporary
execution cleanup; no retained receipt may point only to deleted temporary
paths. Test environment stripping and key conflicts, Cargo config ancestry,
Git environment/redirect poisoning, CI profile pinning, supervisor source
admission and post-admission pathname mutation, and rejection of external or
redirected receipt roots.

The control uses three independently constructed, owned source projections: a
canonical selected-workspace snapshot, an unmodified baseline copy, and one
mutant copy. Baseline and mutant builds use separate `CARGO_TARGET_DIR`s.
Neither copy may alter the candidate checkout. The mutant changes only the
real `write_characteristic` waiter-exit transition that records
`Waiting(id) -> Abandoned(id)` (or its equivalent ledger call); replacement
must match exactly once. The controller records the original and mutant file
hashes and verifies that this is the only source-code difference. Package
manifests, package source, test harnesses, applicable Cargo configuration,
toolchain inputs, and source files remain byte-identical between all three
projections except for that one mutant source file. Preserve the canonical
full manifest and lock bytes even when an isolated workspace needs the single
enumerated workspace-members rewrite and selected lock projection below.

#### Source-derived workspace and locked metadata

Start from the selected `board-vm-bluetooth` package and its registered
`macos_no_radio` integration-test target. Discover candidate local packages
from literal `path` dependencies in the selected package and recursively in
those packages. Inspect normal, dev, build, proc-macro, optional, and every
target-specific dependency declaration, including the root package's test
dependencies. Keep target conditions and dependency kinds in the projection
audit. Resolve each path beneath the canonical Rust package root; require the
target manifest's package identity and any declared package rename to match;
reject path escapes, ambiguous names/versions, symlinks, missing inputs,
workspace-inherited dependencies, and any dependency declaration that is not
an explicit local path. Candidate discovery determines which source and
manifest files Cargo needs to load. It is not the resolved feature graph, and a
candidate package count must never be used as the selected dependency count.
If a selected candidate introduces an external or workspace-inherited
dependency, fail closed and revise this spec before extending the projector.

For each projection, copy every tracked file in the discovered candidate
package directories and every applicable repository/workspace Cargo config and
toolchain input. Record every source and destination path, size, and SHA-256;
reject symlinks and untracked build inputs. Preserve the exact canonical Rust
workspace manifest and replace only its `workspace.members` list with the
discovered candidate package paths. Preserve resolver, excludes, and every
other workspace byte, and record the original-to-projected manifest diff.
Preserve the complete canonical `Cargo.lock` bytes and hash. Create the
projected lock only by retaining the exact canonical lock records for the
discovered local package identities; preserve the original lock header and
record every retained identity and dependency string. Require each retained
lock dependency to name another retained local candidate. Reject duplicate,
missing, or external records. Do not unlock or regenerate a version, omit the
selected package's local pins, or use a fresh latest lock.

Keep source admission synchronized with the repository build cache. Preserve
the current eight mandatory regular-file BLE package inputs, including the
root `.cargo/config.toml` and Rust workspace `.cargo/config.toml`. Legacy
`.cargo/config` files and root `rust-toolchain` or `rust-toolchain.toml` files
are refusal-only inputs until their semantics are modeled. Register those
four exact optional paths for add, modify, and delete change routing in the
live build, saved plans, and exported Kiln input routes, without adding them to
the rootless required-input list returned for a package name.

Export the four names beside the eight required files in the existing
`kiln-legacy-graph/1` `repo_inputs` field; do not add a field or change the
schema. The v1 planner treats a listed path as a file when present, as a tree
when the path is a directory, and as the stable empty-tree digest when it is
absent. The build-tool's rootless `repositoryInputsForPackage(name)` remains
the eight mandatory files; the actual root-aware package hash adds present
optional files only. Change routing must also match tracked descendants below
each refusal path so a directory replacement is selected before cache reuse.

In the real root-aware package hash dispatcher (`hashPackageWithRepositoryInputs`
in `main.go`), append only currently present optional refusal inputs for the
BLE package. A path is optional only when its leaf is genuinely absent. Bound
the read, require regular files and unlinked path components, and fail on
symlinks, directories, stat/read errors, or other inspection failures. Hash
the path and bytes through the existing stable file framing, then resnapshot
all optional paths and fail if membership, mode, or file identity changed
during the operation. Thus absence hashes as the existing mandatory context,
an empty present file gets a distinct framed hash, changed bytes change the
hash, and deletion restores the exact absent context. A refusal-only input
present in a pinned commit must select and invalidate the BLE package before
the cache can skip its controller; once selected, the controller stops before
Cargo with a specific receipt. Do not silently ignore it or treat it as a
supported Cargo configuration.

Only `os.ErrNotExist` for the optional leaf itself means absent. A missing
ancestor, unreadable ancestor, or non-directory ancestor is an inspection
failure and must refuse; mandatory sibling configuration files do not replace
this explicit check.

The optional-file snapshot is an admission boundary for the bytes actually
hashed. Bind the bounded frame read to the admitted file identity and digest;
a second path snapshot alone is insufficient because a path may name different
bytes while the frame is read and then be restored before the second snapshot.
The frame must fail closed if the opened descriptor differs from the admitted
identity, if its bytes differ from the admitted digest, or if the path changes
while reading. Use the repository's existing no-follow component checks,
including Windows reparse-point attributes, before the first optional-file
open; checking only `ModeSymlink` is insufficient on Windows.

Test the actual dispatcher and pre-cache routes for absent, empty, populated,
and removed optional files; committed add/change/delete selection; emitted
and reloaded build-plan affected sets; language unions and
non-consumer/near-match paths; and symlink, type, read, and concurrent
membership failures. Include a deterministic swap-and-restore during the
actual bounded hash dispatch: admit file A, make the bounded frame open/read
file B at the same path, restore A before the post-read path snapshot, and
require refusal rather than returning a key for B. Test the Windows reparse
component path through the same pre-open admission boundary. Test that a
fresh refusal-only input reaches an explicit pre-Cargo failure. Limit the
change-selection guarantee to committed old/new Git changes. Git diff does
not discover untracked files: CI must use a clean committed snapshot, and a
local build that needs untracked optional inputs must use `--force`. Do not
claim automatic untracked-file selection.

The graph wire test must use the real build-tool exporter output and pass
those exact bytes through Kiln's strict `kiln-legacy-graph/1` parser and plan
builder. Pin the expected route independently as the four exact optional names
alongside the existing eight mandatory paths; deriving the test expectation
from the production route slice would let an omitted path pass both sides.

Before metadata or compilation, run the pinned `rustc -vV` once and record its
reported host. Record exact `cargo` and `rustc` executable paths and versions
before isolating Cargo's home; use those already installed toolchain binaries
with the pinned `RUSTUP_HOME` as needed. Do not install or update a toolchain.
Preserve existing native Apple architecture support by accepting only
`aarch64-apple-darwin` or `x86_64-apple-darwin`; refuse other
hosts and never cross-target a binary that will be executed as native. Use the
same resolved host string for canonical, baseline, and mutant metadata
`--filter-platform` and every `cargo test --target <resolved-host>` command.
Keep a separate `CARGO_TARGET_DIR` for baseline and mutant and require each
reported executable to resolve beneath that run's
`CARGO_TARGET_DIR/<resolved-host>/...` before execution. The blocking native
acceptance job must be explicitly macOS arm64 and report
`aarch64-apple-darwin`; an Intel-host run can exercise the same controller but
does not qualify the required arm64 acceptance. This preserves Intel host
support without treating Intel evidence as arm64 evidence.

Run Cargo's actual resolver separately on the canonical, baseline, and mutant
projections with the pinned toolchain, a newly created empty `CARGO_HOME`,
offline mode, and the exact resolved host. Invoke only
`cargo metadata --format-version 1 --manifest-path
<projection>/code/packages/rust/Cargo.toml --locked --offline
--filter-platform <resolved-host> --features
board-vm-bluetooth/macos-no-radio-tests`, with `CARGO_NET_OFFLINE=true`. The
projection keeps the canonical resolver and selected local lock records; Cargo
itself supplies activated features, platform-conditioned edges, targets, and
the resolved package graph. Normalize only the graph reachable from the
selected integration-test package, applying the existing rule that root test
dev dependencies are included but a dependency's unrelated transitive dev
edges are not. Do not hand-build feature activation or infer selected edges
from the candidate path inventory. Use one owned, initially empty Cargo home
for all metadata and build commands in the attempt; keep
`CARGO_NET_OFFLINE=true` and do not substitute an existing shared registry
cache between phases.

Retain the exact command argv/cwd/environment, pinned Cargo/Rust versions,
actual host, all three complete metadata JSON documents and hashes, full
canonical and projected lock bytes/hashes before and after the commands,
workspace rewrite and lock-retention audits, input/source manifests, and
bounded process receipts. Use distinct explicit receipt labels for canonical,
baseline, and mutant metadata phases; retain the existing exact-command,
failure-before-copy, and command-label tests, updating their expected stage
names. Require the normalized Cargo graph and target inventory from the
canonical projection to equal both copies, including package identities,
versions, sources/checksums, active features, target names/kinds, edges and
target conditions. The cold-empty-home receipt must show that the selected
closure has no registry sources and does not include `adler2`. A stale lock,
metadata failure, registry/index access attempt, network requirement, target
drift, or graph mismatch is a hard failure before any copy build. Do not run an
online warm query, `cargo fetch`, unlocked metadata normalization, cache retry,
or unrelated-workspace fetch. Verify after resolution that the canonical full
manifest, full lock, declared source inputs, and candidate checkout status/hash
remain unchanged.

Controller tests must cover target/dev/build/optional local path discovery,
package renames, target-condition retention, and fail-closed handling for path
escape, symlink, missing/ambiguous packages, workspace inheritance, and
registry dependency declarations. Lock projection tests must reject missing
identities, outside edges, and any edit beyond selecting exact canonical
records. Metadata graph tests must include root test-dev edges, omit unrelated
transitive dev edges, and reject feature, target, source, checksum, package, or
edge drift. The exact Cargo command tests must assert one resolved host is used
for all three `--filter-platform` queries, both explicit `cargo test --target`
builds, and artifact containment beneath `<target-dir>/<host>`. A cold-empty
Cargo home metadata acceptance must use the exact candidate lock and prove no
registry sources, no `adler2`, no network/cache-prime command, and an unchanged
full and projected lock. Mocked tests are supporting controller evidence; the
real Cargo metadata receipts remain required.

The retained Linux feasibility probe was built from the earlier `ce12` source
snapshot and filtered for `aarch64-apple-darwin`; it is resolution evidence
only. Comparing the nine candidate package trees and Rust workspace manifest,
lock, and configs at `ce12` and current `6fcc` found only a
`board-vm-bluetooth/CHANGELOG.md` difference in those package trees. The probe
therefore supports selected-workspace feasibility for the unchanged manifests
and Rust sources, but its source-copy hashes do not identify the exact 6fcc
tree and it does not qualify the current head. The controller must retain a
fresh successful metadata receipt from the exact candidate head before either
no-run build. Linux-resolved metadata and a Linux build cannot qualify the
Apple host graph or runtime control.

For each copy, invoke only the selected package and test target, equivalent to
`cargo test --manifest-path <copy>/code/packages/rust/Cargo.toml -p
board-vm-bluetooth --features macos-no-radio-tests --test macos_no_radio
--target <resolved-host> --no-run --message-format=json --locked --offline`;
do not build or test the whole workspace.
Retain the bounded supervisor receipt and identify the `macos_no_radio`
executable from Cargo's artifact JSON by package ID, target name, target kind,
and executable path. Require exactly one matching executable, then record its
resolved path and binary hash and run it directly with a dedicated
deadline-exit-control selector. Cargo compilation and direct execution each
have explicit finite timeouts. A timeout, signal termination, compile failure,
malformed or incomplete output, or unexpected marker is a controller failure,
never a mutant detection.

The direct native scenario is the real public-waiter sequence specified above:
write A sends exactly once and times out at `io_ms = 0`; write B is refused
without a second send; a matching late success for A drains the abandoned
flight; and a fresh write B then sends and completes. The baseline executable
must exit successfully and emit exactly one
`BVMS58_DEADLINE_EXIT_CONTROL=PASS` marker. The mutant executable must reach
the same named assertion and fail specifically with exactly one
`BVMS58_DEADLINE_EXIT_CONTROL=FAIL assertion=late success did not drain the abandoned flight`
marker, with no PASS marker. A compiler error, crash, timeout, skipped test,
or unrelated assertion failure does not satisfy this negative control. The
mutant's semantic failure must use ordinary exit status 1; panic/abort status
(including Rust test panic status 101), signal termination, and late crashes
are rejected even if partial output contains the failure marker.

The controller must use the repository's bounded process-tree supervisor,
route its controller, controller tests executed by BUILD, supervisor, and
selection/configuration inputs as exact Go build-tool inputs for
`rust/board-vm-bluetooth`. The Go graph must select each applicable file for
this consumer, hash its bytes, and test selector/hash behavior, including
overlapping consumers. Add the Python toolchain directive to BUILD where
needed. Preserve the raw command receipts, Cargo metadata snapshots,
source-copy manifests, marker output, and before/after candidate-checkout
status/hash evidence under the established receipts directory. Temporary
copies and targets must be created beneath an owned temporary root and cleaned
only after receipts are durably written. This gate demonstrates only the
specified native synthetic public-waiter sequence and exact mutant
discrimination; it does not establish behavior on physical BLE hardware or
unbounded callback ordering.

### CI artifact retention and qualification

The macOS workflow must retain the receipts produced by the existing
`board_vm_bluetooth_write_controls.py` invocation in `BUILD`. It must not add
a second controller invocation or a separate native verifier. Before the
existing build-tool invocation, record the set of existing controller attempt
IDs under the checkout's `.tools/receipts/board-vm-bluetooth-write-controls/`
root in a job-owned temporary location. After the build, only newly created
attempts are eligible for this workflow run. This boundary prevents a stale
same-commit `run-*` directory from being mistaken for current evidence.

For an eligible attempt, stage only the direct JSON receipts needed to review
the invocation: `latest.json`, `run-state.json`, `control-baseline.json`,
`control-mutant.json`, and the existing `commands/*.json`, source manifest,
and candidate checkout status/hash records. Preserve the stdout, stderr, exit
status, command and source identity already recorded by those receipts. Do not
upload temporary source copies, Cargo targets, executables, or whole checkout
trees. Upload staged receipts with the workflow's existing pinned artifact
action, including hidden files only for this explicit staged receipt set.

Qualification uses the actual checked-out build-job `HEAD` as the candidate
identity; a pull request's synthetic merge commit may differ from its PR head.
The fresh attempt directory basename must equal `run-` followed by the
`attempt` value in `run-state.json`. The current attempt's `latest.json` must name that checkout.
Correlate its run entry to the direct baseline and mutant receipts using the
controller's existing control labels, command arguments, statuses, and binary
hashes; do not require an attempt ID field in control receipts that do not
contain one. A selected successful macOS BLE build qualifies only when one
fresh attempt contains both the passing baseline and the exact semantic-mutant
failure required above. Missing, stale, partial, or mismatched receipts fail
qualification. The workflow still uploads available partial JSON receipts
when the build or qualification fails, but partial evidence never qualifies
the controls.

Selection comes from a valid downloaded build plan's affected-package list.
A valid plan with no BLE package leaves unrelated macOS jobs unchanged. A
missing or malformed plan is an indeterminate selection and must be reported as
such rather than treated as a valid no-match. A non-macOS job does not qualify
the native gate. Artifact retention establishes reviewer access to this
invocation's records; it does not replace the native baseline and mutant result
or extend the source-level claims above.

## Compatibility and non-goals

- A write that returns its existing timeout/error while CoreBluetooth still has
  an outstanding flight leaves that flight abandoned. Subsequent writes fail
  fast with the existing `Link` error until a matching completion drains the
  old flight or the link is dropped. This prevents an old callback from being
  assigned to a newer write; it does not change the original deadline value.
- Reads remain independent of an abandoned write's eventual completion result.
  Existing notification terminal overflow and general callback errors retain
  their established behavior.
- No write retry, cancellation command, reconnect policy, or new deadline
  arithmetic is introduced. No operation-token correlation beyond the local
  one-flight rule is claimed.
- No changes to UUID validation, notification queue budgets, stream framing,
  BVM01 protocol fields, `TransportError` variants, or public method signatures.
- No physical Bluetooth, CoreBluetooth internal-buffer, native runtime, fuzz,
  or memory-safety claim is implied by source review, Linux helper tests, or
  cross-compilation.
