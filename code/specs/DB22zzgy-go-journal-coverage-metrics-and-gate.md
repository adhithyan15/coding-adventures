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

## Gate arithmetic and controls

For every supported runtime build context, compute exact raw counts separately:

* `line_covered / line_eligible >= 95%`
* `branch_covered / branch_eligible >= 95%`

Compare using exact integer arithmetic (`covered * 100 >= eligible * 95`), not rounded display percentages. Require nonnegative counts and `covered <= eligible`. A zero denominator is N/A and fails release unless an independent complete inventory proves there are no obligations; the Journal has nonzero line and branch obligations. Do not pool across contexts or use compile-only evidence.

Validate two control classes. First, remove one real reachable line witness and one real branch-edge witness in scratch controls; each must lower its corresponding numerator with denominator fixed, but need not individually push a large package below 95%. Second, use exact-count threshold fixtures where 19/20 passes and 18/20 fails, independently for line and branch, plus a line-only failing control and a branch-only failing control. The gate must accept the passing controls and reject every failing control. Keep fixtures and harness out of the Journal production denominator.

## Package and tool coverage

The production Go statement profile on Journal HEAD `b6777fe8f054bbbf5f7f7e70213b421c528acded` is 86.9% (259/298 statements); its profile SHA256 is `dcf177f258589c3da4a60067a022c2991e4e65f4da522e605e9094b18060e6d2`. This is diagnostic only and establishes neither line nor branch coverage.

The current statement-profile gaps cluster in `OpenSession` reader construction/geometry/limit paths (approximately lines 170–274), `BeginCreate`/`BeginCleanup` exhaustion paths (298–350), `appendEvent` error/defensive paths (445–521), and `consumeStateWork`/`attachLastObservation` (609–620). Classify every exact zero-count block against existing tests and public lower-API contracts before proposing tests. Do not assume a zero-count block is public-reachable; the unknown-cleanup replay path is already covered. Do not add impossible-state seams, fabricate lower receipts, weaken guards, or delete defenses to raise a percentage. Reachable faults require contract-valid public tests that assert effects/errors; defensive unreachable states remain documented and cannot be excluded from the denominator.

If the measurement tool is committed as production tooling with the release, it is itself a shipping component and must independently pass the same line and branch thresholds. Inventory its own production sources and contexts; do not hide it as test code. Golden data and test-only harnesses are excluded only when they are genuinely test-only. A separate independently checked golden oracle must verify exact expected raw IDs/counts; it cannot use the tool's own percentages as its expected result. An unqualified measurement tool may remain an unpublished prototype but cannot be silently shipped or excluded.

## Release phases

1. **Metric-spec gate:** Root and independent reviewer accept this exact full spec SHA. No backend implementation or coverage claim is authorized by the spec commit alone.
2. **Backend acceptance:** pin the backend, validate Go 1.26.1/module context, pass every golden fixture, demonstrate complete inventories and exact raw results, and prove fail-closed handling. Any unsupported current Journal syntax blocks the gate.
3. **Coverage repair:** only after a separately approved implementation scope, add meaningful tests for reachable gaps or review a behavior-preserving refactor. Do not distort behavior or denominator. Re-run all ordinary Journal tests, maintained recipes, race/vet, and backend coverage on the final exact source.
4. **Release gate:** each supported runtime build context independently passes both 95% raw ratios and source reconciliation; compile-only contexts are not runtime passes. Retain complete manifests, raw counts, logs, versions, commands, and security review against the exact full tested SHA before publication.

## References and limitations

The Journal runtime contract remains DB22zzg9. Official `rillig/gobco` master commit `7a099954a61f3955163d5cef03e884c2e72622dd` has condition coverage by default and a `-branch` mode for if/conditional-for/tagged-switch/type-switch conditions. It does not instrument `ast.RangeStmt`, documents select as unsupported, and copies only the selected module; it cannot alone qualify Journal's complete C1 denominator, and its module-copy behavior risks losing local replacements. `jba/cover` documents Go 1.26 overlay support and range zero-iteration diagnostics, but it does not emit a complete raw branch numerator/denominator. `RKrakhofer/branchcov` documents range/select analysis but excludes outcomes it calls undecidable, violating this no-exclusion rule. `fupacat/bcov` rejects select and has a PolyForm Strict noncommercial license. None has been installed or run for release evidence.

This gate measures tested behavior. It does not prove crash durability, physical storage identity, token freshness, host permissions, or behavior on a platform where tests were not executed.
