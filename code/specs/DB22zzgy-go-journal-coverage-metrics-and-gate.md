# DB22zzgy — Journal line and branch coverage metrics and release gate

## Status and scope

This specification defines the coverage metrics and release gate for `storage-lsm-run-intent-journal`, whose runtime API and behavior are specified by DB22zzg9. It adds no runtime behavior. A passing ordinary Go statement-coverage report is not a pass for either metric below.

The package is releasable only when **both** line coverage and complete C1 branch coverage are at least 95% for every supported runtime build context. Report raw covered and eligible counts as well as the percentages. Do not pool across packages or build contexts. Compile-only results do not establish runtime coverage. If any supported runtime context lacks an executable coverage run, the gate remains blocked until the runtime support matrix and evidence are resolved. The current Go source inventory has `journal.go` as the production source for linux/amd64, windows/amd64, and linux/386 metadata; tests are excluded from the production denominator. These metadata results are not native runtime coverage claims for Windows or 386.

The gate is bound to the full tested source commit, Go version, build tags, package path, test invocation, backend version, and production-file inventory. Every active production source file in every supported context must reconcile with the coverage manifest. Missing, extra, ambiguous, unsupported, or unmapped source items fail closed; no exclusion may hide an outcome.

## Line coverage

Line coverage uses physical source lines containing runtime AST-node start positions. A line is eligible when its physical line contains the start token of at least one runtime node in the whitelist below. A line is covered when a probe at an eligible node's actual runtime entry point is reached. A line with several eligible nodes has one line ID and is covered once if any mapped node is entered. Publish the complete eligible-line inventory and hit-line set.

| Runtime node role | Eligible source position and behavior |
| --- | --- |
| Executed statement | `AssignStmt`, `ExprStmt`, `ReturnStmt`, `IncDecStmt`, `IfStmt`, `ForStmt`/`RangeStmt`, `SwitchStmt`, supported `BranchStmt` (`break`/`continue`), and local/package `var` declarations including zero initialization. Count the statement keyword/operator start when execution reaches it. |
| Runtime expression | Literals and identifier reads in runtime contexts; calls and conversions; comparisons, logical and unary expressions; selectors, indexes, slices, dereferences, and composite literals. Count the expression's start token when reached. A selector field token on its own later line is an eligible selector-access node; if physical-line attribution is ambiguous, fail closed. A package or type identifier used only to name a function or type is not a runtime read. |
| Runtime initializer | Package-level and local initializers, including package `errors.New(...)` calls and zero-initialized declarations. Runtime constant-valued arguments, initializers, returns, and predicates are eligible. |
| Composite/case expressions | Composite-literal creation, each runtime map key/value and field value expression on a separate line, and each runtime switch case-comparison expression. Struct field names used only as keys are excluded. A default keyword is not a separate runtime node; the final false branch counter proves that route. |
| Function literal | Count the `func` literal creation line when its value is evaluated. Count body nodes only when invocation reaches them. |

Comments, blank lines, delimiters, type-only syntax, const declarations, labels, and struct field names used only as keys are not eligible. Constant-valued expressions used at runtime remain eligible. Parentheses are transparent. Assignment lvalue expressions that execute are eligible but are not wrapped as values. A type/callee identifier used only for naming a function or type is not a separate runtime read.

Probe nodes at their actual entry positions, not only at a parent statement start. A hit Go coverprofile block does not prove every physical line in its span executed: panic, return, or short-circuit can skip later nodes. A line with a reached node is covered; later nodes on other lines that did not execute remain uncovered. On a continuation line, a runtime constant argument, initializer, map key/value, or selector access is eligible if its node starts there and is reached. The definition is fixed; a safe, validated implementation of node-entry probes remains required before release.

## Complete C1 branch coverage

Branch coverage counts unique conditional CFG edges. It is not condition coverage or MC/DC. Count each edge once; do not add a compound-expression result pair or clause-entry event when that would duplicate an edge.

* An `if P` has the `P=true` edge to its body and the `P=false` edge to `else` or continuation.
* In `A && B`, `A=true` evaluates `B` and `A=false` skips it. `B` has C1 true/false edges only when its result itself chooses distinct control-flow continuations. Thus `if A && B` has four IDs (`A` true/false, `B` true/false); `return A && B` has only `A`'s evaluate/skip edges because `B`'s value is returned, not a decision. `A || B` is symmetric: `A=true` skips `B`, `A=false` evaluates it. Apply this context-sensitive rule in all expression contexts. Unary `!` relabels edges and adds none. A boolean-returning call used by an `if` has caller true/false edges plus any distinct short-circuit edges inside the callee.
* A conditional `for` has a condition-true/body-backedge edge and a condition-false/normal-exhaustion edge. A `range` has an implicit iteration-guard true/body edge and false/normal-exhaustion edge. A zero-iteration run is a required golden path witness, not an additional C1 denominator item. Break, return, and panic are not the false/exhaustion edge. An unconditional `for {}` has no condition edge; decisions inside it, including the Journal's `if !more` break, are counted normally.
* A tagged `switch` evaluates its tag once and models implicit `tag == caseExpr` comparisons in Go source evaluation order. Each evaluated comparison has true/false edges. True is the clause-dispatch edge and is not counted again as clause entry. False proceeds to the next comparison/clause. For a multi-expression case, each expression is a distinct comparison and later expressions run only after false. The final all-false edge is the explicit default route or no-match route, not a second fallback edge. A tagless boolean switch follows the same context-sensitive CFG rule as `if` and short-circuit expressions. `fallthrough` is unconditional, but v1 rejects it as unsupported.
* V1 rejects type switches, `select`, goto/labels, and range-loop break/continue if any occur in production source. Unsupported syntax is never removed from the denominator. A select without default blocks when no case is ready, so there is no synthetic “no-ready” outcome; any later select support must model the actual communication cases and explicit default only.

For v1, the Journal production source has two ranges (padding bytes and event/create recount), one unconditional loop, two tagged switches (`lower.Stage`, `reflect.Kind`), no type switch/select/fallthrough/goto/labels/range-loop break/continue, and short-circuit expressions in guards and return expressions. The supported break is inside the unconditional loop. If source changes add a construct outside this inventory, update and approve this metric specification before measuring it.

## Backend and evidence contract

The backend must be pinned by full source commit, license, Go version, and reproducible build inputs. It must parse and type-check every production file in each supported build context while preserving the exact Journal module context and its 17 relative `replace` directives (18 modules including Journal). Any staging is scratch-only and byte-verified. Generate a deterministic inventory manifest with source SHA, context, package/file set, line IDs, branch IDs, source byte offsets, node roles, and rewrite positions.

A suitable candidate is a package-scoped Go AST/type-checker that emits scratch instrumented copies and runs existing tests through Go's build overlay. Use type information from the real package graph, obtained with Go 1.26 `go list -deps -export -json` and an export-data importer lookup. Reject unknown AST nodes, incomplete inventories, type-check failures, unresolved import/build contexts, and unsafe rewrites. Do not alter the tracked package source to collect coverage.

Counters use deterministic IDs and zero-initialized fixed-size `atomic.Uint32` hit bits with `Store(1)`, preventing increment overflow. Counter storage must exist in zero state before package-level runtime initializers execute. Snapshot all expected package bits only after a normal, complete test-process run; missing snapshots, failed tests, abnormal exit, duplicate/unknown IDs, or incomplete data fail the gate. The current Journal package has no `TestMain`; v1 generates a wrapper that runs `m.Run`, persists a complete snapshot, and preserves the result. V1 rejects a package with an existing `TestMain` rather than replacing or competing with it.

Expression wrappers must preserve static type, contextual typing, evaluation count/order, panic timing, named types, and addressability. A single-value lazy wrapper is allowed only with type-checker-derived result types and a proven semantics-preserving rewrite. Never wrap untyped constants, generic-inference sites, tuple-valued calls, assignment lvalues, or addressability-sensitive expressions blindly. A same-line tuple assignment such as `reader.Next()` is covered by its statement-entry line probe without wrapping the multi-result call. Continued call/composite arguments and values require probes at their individual runtime node entries; if a context cannot be wrapped without changing semantics, reject it rather than omit its source line.

Golden fixtures define exact expected line/branch IDs and counts independently of the backend. They must cover package initializers before snapshots, generated TestMain success/failure and existing-TestMain rejection; panic before a later line, early return, short-circuit RHS on a later line, multiple statements on one line, and runtime constants on continued lines; nested short-circuit trees in `if`, return, assignment, and call arguments with side-effect order; named bool/contextual constants; tuple calls; `&T{...}` addressability; map keys/values; function-literal creation versus invocation; tagged/tagless switches, multi-expression cases and default/no-match; range zero iterations versus normal exhaustion after iterations; and panic/early return not misreported as exhaustion. Compare original/overlay values, evaluation order, errors/panic identity, side effects, process exit, and the exact expected raw inventory. Any mismatch fails backend acceptance.

The metric spec fixes the metric and rewrite obligations. Backend acceptance and release qualification require future successful golden validation. A reported percentage from an unvalidated backend is not release evidence.

## Host interfaces and fault-injection contract

These interfaces apply to the coverage inventory, fixture overlay driver, and artifact validator. They do not add host capabilities or interfaces to the Journal runtime API in DB22zzg9. Keep AST traversal, line/branch ID generation, rewrite planning, exact count arithmetic, and ID validation pure. Inject only host effects at the boundary that actually uses them; do not add a broad dependency container or mutable service locator.

The reusable measurement core accepts these narrow contracts:

1. **Rooted fixture inputs.** `RootedFixtureFS` is opened for the canonical, task-owned fixture root and accepts only the fixed flat allowlist of fixture names. Its `OpenRegular(name)` operation performs a root-relative no-follow open and verifies regular-file type on the opened handle. `os.Root` containment alone is insufficient because it may follow an in-root symlink. A check-then-open sequence using `Lstat` followed by an absolute `Open` is not an acceptable substitute. If a supported host lacks an atomic root-relative no-follow primitive, the adapter returns unsupported before reading a fixture or launching a process. The interface exposes only the exact-byte reads and sorted directory listing needed to bind source bytes and module identity; it does not grant recursive traversal or writes.
2. **Process execution.** `CommandRunner` accepts a value command specification with an absolute executable, exact argv, canonical working directory, complete explicit environment, expected GOOS/GOARCH/tags, timeout, and separate stdout/stderr byte caps. Cap each stream at 4 MiB; timeout a metadata command after 2 minutes and a fixture test command after 5 minutes. The runner clones argv and environment inputs before launch. `CommandResult` separately records `Started`, `StartErr`, `ExitCode`, `Signal`, `TimedOut`, `Canceled`, `WaitErr`, `CleanupErr`, bounded stdout/stderr, and per-stream truncation flags. A nonzero exit is an exit status, not a transport error. Start, wait, and cleanup errors coexist without overwriting one another. A timeout, cancellation, signal, output truncation, or cleanup error invalidates the run. Core code in `BuildManifest`, `gitHead`, `gitClean`, `listExports`, and `runtimeVersion` uses this contract rather than constructing commands directly.
3. **Export data.** `ExportDataOpener` opens only exact export paths reported by the pinned Go command. Its streaming reader is byte-bounded at 256 MiB per export, reports short/read/type-check failures, and closes every handle exactly once. Since `go/importer` may ignore `Close` errors, the wrapper records close status independently and the caller checks it after type checking. An export open, read, parse, size-limit, or close failure means no typed inventory.
4. **Run artifact directory.** `ArtifactRunFactory` accepts a run ID of
   1–64 ASCII letters, digits, or hyphens and creates one exclusive `0700`
   run directory relative to a pinned parent-directory handle. On Linux,
   `OpenParentRoot` validates the opened handle with `fstat`: it must be a
   directory owned by the effective UID; owner read/write/search bits must
   all be set; group and other write bits must be clear; and setuid, setgid,
   and sticky bits must be clear. Group and other read/search bits are
   allowed. The check is against the opened descriptor after the existing
   pre-open/opened-identity comparison. Before every run creation, recheck
   the same pinned parent descriptor with `fstat` and apply the same policy
   before `mkdirat`.

   After `mkdirat` and descriptor-relative no-follow `openat`, validate the
   opened child descriptor with `fstat` before returning or transferring a
   run handle. The child must be an effective-UID-owned directory with
   ordinary permission bits exactly `0700` and no setuid, setgid, or sticky
   bits. If the umask or filesystem yields another child mode, refuse rather
   than chmod or accept it. If child open/stat/validation fails after
   `mkdirat`, close an opened child descriptor exactly once, preserve the
   primary and cleanup errors separately, leave the unverified name in place
   for audit, and never adopt or transfer it. Do not delete or rename an
   unverified path: `mkdirat` supplies no descriptor with which to prove
   that a later-opened name is the directory it created.

   These checks establish the owner and mode observed on the pinned parent
   and opened child descriptors; they do not prove inode identity between
   `mkdirat` and `openat`. They protect against other-UID writes only while
   the host honors the observed mode bits. They do not defend against a
   hostile same-UID process, privileged actor, or concurrent same-owner
   permission/namespace mutation. The deployment must trust the same-UID
   owner and host, and the implementation must not claim protection beyond
   that boundary. ACLs, id-mapped mounts, network-filesystem behavior, and
   user-namespace mappings are not independently enumerated by this
   `fstat` mode policy. Empty/oversized/path-containing IDs, collisions,
   `mkdirat`/open failures, wrong-root paths, symlink leaves, and
   non-directory leaves fail closed. An unsafe parent mode or owner fails
   before `mkdirat` and before command start. After a successful `mkdirat`,
   a child open/stat/policy failure fails before returning a run handle,
   transferring a child descriptor, creating a snapshot, or starting a
   command; the unverified directory may remain for audit.
5. **Snapshot writing and reading.** `SnapshotStore` is bound to the newly created run handle and creates one artifact by an exclusive relative name. The fixed ordering is create, encode/write, sync only after complete encode/write success, then close exactly once on every path. Keep the first encode/write/sync failure as the primary write error and retain close failure separately. A partial failed artifact may remain for audit but is invalid and is never deleted or reused as a pass. `SnapshotReader` is bound to the same run handle and exact artifact name; it performs a root-relative no-follow regular-file open, applies a 64 MiB byte limit, and rejects path traversal, symlinks, non-regular files, truncation, oversized data, or data that changes during validation. It cannot read another run's output.
6. **Environment and CLI boundary.** A pure builder produces the entire child environment from explicit inputs. Only the native CLI adapter may obtain reviewed host values; reusable code does not call `os.Environ`, `os.Setenv`, or mutate process globals. Split `RunCLI(args, stdin, stdout, stderr, deps) int` from `main`, and keep `os.Exit` in `main` only. JSON encode, short-write, stderr, argument, and exit-selection failures are testable through passed streams. Native adapters are ordinary Go code, not generated, sealed, or sandboxed merely because interfaces exist. Before any production integration, prove every host effect crosses the injected contracts, including the generated fixture `TestMain` boundary; record any capability-generation or attenuation gap, and do not claim interface-based confinement as a security property.

The driver, test process, snapshot, and validation results are distinct. The test result preserves actual start/exit/signal status. Snapshot output preserves write-primary and close errors. Validation preserves source SHA, full expected ID set, run ID, toolchain, context, and malformed/missing/extra hit errors. Overall qualification fails on any failed result; a snapshot failure must not rewrite a nonzero test status, and a passing test without a valid snapshot is not a measurement. Panic or abnormal termination with no complete snapshot is a driver failure, never an all-zero successful artifact. Each invocation uses a fresh run directory and unique artifact name.

Required injected faults include: wrong package root/module/head/context; symlink, non-regular, missing, extra, unreadable, partial, or changed fixture inputs; command start failure, nonzero exit, timeout, cancellation, signal, malformed or partial stdout, stderr truncation, wrong toolchain, and cleanup failure; missing/short/corrupt export data and an export-reader close failure; run-ID traversal, mkdir collision/failure, symlink or wrong-root leaf; snapshot create collision, permission error, encode error, write error, short write with nil error, sync error, close error, and simultaneous primary plus cleanup failure; snapshot-reader traversal/symlink/short/oversized/stale data; wrong source/context/toolchain/run ID, malformed schema, duplicate/missing/extra IDs, nonbinary hits, and invalid counts. Retain the failed artifact with invalid status for diagnosis when a write partially succeeded.

Fault tests inject one fault at a time and pairwise combinations across process, export, run-directory, snapshot writer/reader, and cleanup states. A deterministic state-machine fuzz test explores operation order and rejects any artifact without full provenance and successful required operations. Compiling negative mutations independently swallow source-hash, exact-ID, snapshot create/write/`Sync`/`Close`, snapshot read, export-reader `Close`, process cleanup, and run-directory errors; each must be killed by a focused public assertion for that check. Snapshot `Close` has its own mutation and assertion, separate from `Sync`, export-reader `Close`, and process cleanup mutations. Preserve an export close error even if the standard importer ignores it. Error and panic identity is asserted within each original or overlay process, then the resulting boolean/category trace is compared across processes; pointer identity across processes is not meaningful. Fakes are fixture-test evidence only, never evidence from Journal or a shipping package.

Every process test passes a complete injected environment and a scratch-owned `TMPDIR`. It must not call `t.Setenv`, `os.Setenv`, or mutate the parent process environment; it must not inherit `PATH` lookups or write to system `/tmp`. The native CLI adapter is the only boundary permitted to read reviewed host values.

The reviewed Phase R/S candidate passed its finite fixture/fault suite and 32 named controls on exact pinned source, but it has not instrumented the Journal source or measured Journal line/branch coverage. Its inventory, instrumentation, line measurement, and branch measurement flags remain false. It may be included only as the unqualified Draft diagnostic package specified below; its fixture results are not Journal backend acceptance or release evidence.

## Gate arithmetic and controls

For every supported runtime build context, compute exact raw counts separately:

* `line_covered / line_eligible >= 95%`
* `branch_covered / branch_eligible >= 95%`

Compare using exact integer arithmetic (`covered * 100 >= eligible * 95`), not rounded display percentages. Require nonnegative counts and `covered <= eligible`. A zero denominator is N/A and fails release unless an independent complete inventory proves there are no obligations; the Journal has nonzero line and branch obligations. Do not pool across contexts or use compile-only evidence.

Validate two control classes. First, remove one real reachable line witness and one real branch-edge witness in scratch controls; each must lower its corresponding numerator with denominator fixed, but need not individually push a large package below 95%. Second, use exact-count threshold fixtures where 19/20 passes and 18/20 fails, independently for line and branch, plus a line-only failing control and a branch-only failing control. The gate must accept the passing controls and reject every failing control. Keep fixtures and harness out of the Journal production denominator.

## Package and tool coverage

The archived Go statement profile on historical Journal HEAD `b6777fe8f054bbbf5f7f7e70213b421c528acded` is 86.9% (259/298 statements), SHA256 `dcf177f258589c3da4a60067a022c2991e4e65f4da522e605e9094b18060e6d2`. It is historical diagnostic evidence only, is not bound to current PR head `dc17f22258ca5196dcfd63d6442bdbeddc26a3d1` or its integrated tree, and establishes neither line nor branch coverage.

The current statement-profile gaps cluster in `OpenSession` reader construction/geometry/limit paths (approximately lines 170–274), `BeginCreate`/`BeginCleanup` exhaustion paths (298–350), `appendEvent` error/defensive paths (445–521), and `consumeStateWork`/`attachLastObservation` (609–620). Classify every exact zero-count block against existing tests and public lower-API contracts before proposing tests. Do not assume a zero-count block is public-reachable; the unknown-cleanup replay path is already covered. Do not add impossible-state seams, fabricate lower receipts, weaken guards, or delete defenses to raise a percentage. Reachable faults require contract-valid public tests that assert effects/errors; defensive unreachable states remain documented and cannot be excluded from the denominator.

If the measurement tool is committed as production tooling with the release, it is itself a shipping component and must independently pass the same line and branch thresholds. Inventory its own production sources and contexts; do not hide it as test code. Golden data and test-only harnesses are excluded only when they are genuinely test-only. A separate independently checked golden oracle must verify exact expected raw IDs/counts; it cannot use the tool's own percentages as its expected result. The reviewed Phase R/S source is a bounded fixture implementation, not a Journal measurement. The existing Draft PR may include the unqualified diagnostic package specified below; source publication in the Draft is not release qualification. The tool must not emit qualifying percentages while its completeness, instrumentation, and measurement flags are false. It is production tool source for the final gate and cannot be hidden or excluded.

## Release phases

1. **Metric-spec gate:** Root and independent reviewer accept this exact full spec SHA. No backend implementation or coverage claim is authorized by the spec commit alone.
2. **Backend acceptance:** pin the backend, validate Go 1.26.1/module context, pass every golden fixture, demonstrate complete inventories and exact raw results, and prove fail-closed handling. Any unsupported current Journal syntax blocks the gate.
3. **Coverage repair:** only after a separately approved implementation scope, add meaningful tests for reachable gaps or review a behavior-preserving refactor. Do not distort behavior or denominator. Re-run all ordinary Journal tests, maintained recipes, race/vet, and backend coverage on the final exact source.
4. **Release gate:** each supported runtime build context independently passes both 95% raw ratios and source reconciliation; compile-only contexts are not runtime passes. Retain complete manifests, raw counts, logs, versions, commands, and security review against the exact full tested SHA before publication.

## References and limitations

The Journal runtime contract remains DB22zzg9. Official `rillig/gobco` master commit `7a099954a61f3955163d5cef03e884c2e72622dd` has condition coverage by default and a `-branch` mode for if/conditional-for/tagged-switch/type-switch conditions. It does not instrument `ast.RangeStmt`, documents select as unsupported, and copies only the selected module; it cannot alone qualify Journal's complete C1 denominator, and its module-copy behavior risks losing local replacements. `jba/cover` documents Go 1.26 overlay support and range zero-iteration diagnostics, but it does not emit a complete raw branch numerator/denominator. `RKrakhofer/branchcov` documents range/select analysis but excludes outcomes it calls undecidable, violating this no-exclusion rule. `fupacat/bcov` rejects select and has a PolyForm Strict noncommercial license. None has been installed or run for release evidence.

This gate measures tested behavior. It does not prove crash durability, physical storage identity, token freshness, host permissions, or behavior on a platform where tests were not executed.

## Child-process artifact binding addendum

This addendum narrows the fixture-only prototype's process boundary. It does not authorize prototype implementation by itself, Journal execution, backend acceptance, production integration, or a coverage claim. It does not alter DB22zzg9, the metric definition, Journal runtime/tests/build/module files, or release thresholds. The Journal repository remains frozen until a separate implementation task. The fixture prototype remains unqualified, and ordinary Go interfaces are injection points rather than sealed capabilities.

### Parent-created run binding

`CommandSpec` carries an optional opaque `RunArtifactBinding`. A snapshot-producing command must receive exactly one binding returned by the parent `ArtifactRunFactory`. The binding identifies one already-created run directory and one permitted leaf, `snapshot.json`; it does not carry an arbitrary child-authorized path. No child path reopen, environment-provided artifact path, inherited current directory, or fallback adoption is allowed.

On Linux, before `Start`, the native adapter duplicates the parent's already-open run-directory handle and creates a dedicated status pipe. It passes the directory duplicate as child descriptor 3 and only the pipe's child write end as descriptor 4 using `exec.Cmd.ExtraFiles`. The parent retains its original run-directory handle for same-run reading and the pipe read end. Before transfer, the parent captures the directory device/inode identity. That identity is provenance only; it is neither path authority nor a claim that ordinary Go interfaces are sealed.

The native adapter verifies descriptor 3 in the child is a directory with the captured device/inode identity and descriptor 4 is a writable pipe before any file I/O or `m.Run`. A matching run ID alone cannot authorize a different directory. The child writer is bound to descriptor 3 and may create only `snapshot.json`, exclusively and once. Wrong/missing/closed descriptors, wrong descriptor kinds or identity, wrong run/source/context/toolchain identity, duplicate binding/create, or unsupported transfer fail closed. A platform without a reviewed handle-transfer adapter rejects before process start; it must not reopen a path.

Before `Start`, any directory-duplication or pipe/setup failure prevents launch. If `Start` fails, the runner closes every parent-owned pipe end and duplicate exactly once and preserves start and cleanup outcomes separately. Immediately after successful `Start`, the parent closes its pipe-writer copy exactly once and records any close error before waiting. The child owns only its inherited directory and pipe-write descriptors; the parent keeps its independent run-directory handle and pipe reader. Descriptor ownership is never shared by closing one owner's copy on behalf of another.

### Child result record

The generated fixture `TestMain` uses a narrow child-local adapter for descriptors 3 and 4. Run ID, source digest, package/build context, tool version, and expected IDs are explicit provenance inputs, not path authority. The child writes one bounded JSON status record, at most 16 KiB, after snapshot handling and after its one close attempt on descriptor 3. The record has a fixed schema/version, `complete` marker, identity fields, binding result, `m_run_attempted`, nullable `reported_m_run_status`, snapshot primary-error category, snapshot-close-error category, and child directory-descriptor-close-error category. Error categories are bounded values; cross-process pointer identity is not claimed.

If binding fails before `m.Run`, the record reports `m_run_attempted=false` and `reported_m_run_status=null` when descriptor 4 remains usable. It must never invent a zero status. If `m.Run` returns, attempted is true and the exact integer status is reported. Child snapshot writing keeps create, encode/write, sync-after-complete-write, and one close attempt in order; write/sync primary and snapshot close errors are separately reported. The child closes descriptor 3 once, builds/writes the status record, then closes descriptor 4 once.

If status writing or final descriptor-4 close fails and reported `m.Run` status is zero, the child forces a nonzero actual process exit. If `m.Run` already returned nonzero, preserve that reported status when possible; the run already fails qualification. The final pipe-close error cannot be self-reported over the pipe after it closes, so that is an explicit uncertainty boundary. Do not infer transport success solely from actual exit code 125 or any other number; an `m.Run` status may have the same value.

### Parent collection and qualification

Immediately after successful `Start` and parent pipe-writer close, the runner drains the status pipe concurrently with process wait. The bounded reader uses a deadline-aware nonblocking/polling loop, so a record larger than the kernel pipe buffer cannot deadlock the child against `Wait`; it does not rely on another goroutine closing a descriptor during a blocked read. It accepts at most 16 KiB, reads one extra byte to detect overflow, and on overflow marks the channel invalid and closes the reader once to stop further writes. It has a bounded deadline. After process wait, the runner joins the reader. The reader owner closes the read end once on EOF or its bounded error/deadline path. Parent writer/read cleanup errors are recorded separately from the primary process outcome.

The parent accepts exactly one complete valid status record followed by EOF. It rejects missing records, early EOF, malformed/truncated/oversized data, extra bytes or a second record, wrong identity, and pipe read/close failures. Actual OS exit code, signal, timeout/cancel, wait error, and cleanup result remain distinct from `m.Run` status and child binding/snapshot/close categories. A nonzero process exit is not reinterpreted as a transport result. Parent snapshot reading then uses its retained handle for the same run and exact leaf, with rooted no-follow regular-file open, size cap, stable file identity/content-hash checks, exact IDs, and an observed close result. Failed artifacts remain for audit but are invalid and cannot be reused.

Qualification requires all of these at once: `m_run_attempted=true`; reported `m.Run` status is zero; actual process exit is zero with no signal, timeout, cancellation, or wait error; one complete valid status record followed by EOF; successful binding, snapshot primary/close, and child directory-close categories; valid same-run snapshot identity and exact expected IDs; and nil parent pipe/run/read/close cleanup errors. Missing or ambiguous status-channel evidence fails closed. A test that exits zero without a valid snapshot is not a measurement.

### Required transfer and status fault controls

Tests cover absent/wrong/duplicate binding, invalid run ID, unsupported platform, directory-dup failure, pipe creation/transfer failure, start failure, ordinary nonzero exit with empty signal, wait error, timeout, cancellation, and signal. They prove the parent reader remains usable after child descriptor close and every owned descriptor/end is closed once. Start failure closes both parent-owned pipe ends and the directory duplicate. Successful start closes the parent writer immediately, drains concurrently, and closes the parent reader once.

Child checks cover missing/closed/wrong-kind descriptor 3 or 4, wrong directory device/inode, wrong run/source/context/toolchain, binding failure before `m.Run`, snapshot create/write/short-write/sync/close failures, child directory-close failure, status write/close failure, malformed or oversized status, and nonzero test status alongside snapshot failure. Status tests distinguish `m_run_attempted=false` with null status from an attempted zero. Exit 125 is tested as an ordinary nonzero process fact, without assuming it uniquely identifies a transport failure. If final status write/close fails after a reported zero, actual exit must be nonzero and the parent must reject qualification; if status is already nonzero, retain the reported status and mark channel/close uncertainty honestly.

Parent checks cover concurrent status draining, exact 16 KiB boundary and overflow, EOF, missing/partial/duplicate records, wrong provenance, reader timeout, read/close errors, parent writer-close cleanup failure, snapshot open/read/size/hash/stability/close errors, changed content, and leaf swapping. Pairwise and ordered-fault cases include status failure plus process nonzero, timeout plus missing status, parent read failure plus cleanup failure, child snapshot failure plus directory-close failure, and child status failure plus otherwise-zero `m.Run`. Fuzzed operation orders must never accept an invalid artifact or close a resource twice. A compiling mutation that swallows `SnapshotSink.Close` remains separate from sync, export-close, process-cleanup, status-pipe-close, and run-directory-close mutations.

Process tests use a complete explicit environment and scratch-owned `TMPDIR`. They do not call `t.Setenv` or `os.Setenv`, inherit `PATH`, or write under system `/tmp`; executable paths are absolute. Test exit, snapshot status, child descriptor cleanup, status-pipe result, parent process result, and driver result remain separately testable. Fakes validate fixture-test behavior only, never Journal or shipping-package coverage.

## Draft-only measurement tool adoption

The proposed package is `code/programs/go/journal-coverage-gate`, module
`github.com/adhithyan15/coding-adventures/code/programs/go/journal-coverage-gate`,
with canonical capability-manifest identity `go/journal-coverage-gate`,
following the schema's `language/dirname` rule. This logical build identity is
distinct from the physical repository path and module path; neither is renamed.
Its production Go
source is `main.go`, `instrument.go`, `host.go`, `host_linux.go`,
`host_unsupported.go`, and generated `gen_capabilities.go`; the child helper
template in `instrument.go` remains production tool source. The current
capability-cage generator emits self-contained source using standard-library
imports, so the tool stays standard-library-only; verify actual output when
generating. The current capability analyzer recognizes package identities only below
`code/packages/...`, so it continues to report this program module as
unsupported after the manifest identity is corrected. Retain that nonpassing
result; do not spoof the identity, modify the analyzer or schema, or claim an
analyzer pass. The tool's module,
31 fixture module manifests, and generated-source inputs remain in ordinary
repository inventory; none is exempted by location.

The exact S140 import baseline and destination mapping are recorded by the
separately reviewed adoption map. Four generated Journal inventory JSON
snapshots are not adopted. The first increment reports
`inventory_complete=false`, `instrumentation_complete=false`,
`line_measured=false`, `branch_measured=false`, and `coverage_status=unmeasured`;
it emits no Journal percentages. Linux/amd64 is the only native measurement
execution context with current fixture evidence. Windows/amd64 and Linux/386
metadata can be inventoried from Linux, but compile-only or metadata results
are not runtime evidence. The Journal's supported runtime contexts remain
Linux/amd64, Windows/amd64, and Linux/386; no context is dropped.

The tool is a separate component for final qualification. Its parser,
instrumenter, host adapters, CLI, and generated runtime template are in its
own complete production inventory. The Journal and tool must each pass
independent raw line and branch ratios of at least 95% in every applicable
supported context. A fixture pass or ordinary statement-coverage profile is
not a metric pass. The Draft remains not-ready and automatic merge disabled
until both components meet the unchanged gate on exact tested heads, all
required checks pass, and exact-head security review is accepted.
