# BVM11l: Go capability analysis direct helper summaries

**Status: A1 is implemented in PR #20942, based on PR #20918, which is merged to `main`. No terminal current-head CI qualification has been observed for #20942; required checks remain pending. Parent PR #20918 Windows job 146029892308 reported the analyzer built; that result applies to the parent source, not this refreshed #20942 candidate. This specification does not qualify the Go SDK or imply a scanner PASS.**

## 1. Purpose and boundary

BVM11j §4.4 deliberately leaves a caller-provided parameter or returned handle coarse. A bounded precision step is useful for direct, private helper calls, but a helper name or reachable-call graph alone cannot prove that all uses of a handle are understood. Go SDK #20888 has direct helper flows and also exported-owner, adapter, and callback flows that require separate treatment.

This specification defines **A1**, a narrow part of the A increment in #20922. It derives source-backed summaries only for eligible same-scope direct calls, then discharges only the exact use obligations that the summary proves. It does not broaden a capability manifest, infer authority from a function name, or create an SDK adoption PASS.

A1 summaries apply only to package-level functions that are unexported, non-generic, non-variadic, source-present, and type-correct in the active scope. The call must be a direct `*ast.Ident` call whose `go/types` `Uses` entry resolves to that exact source function object. Selector calls, function values, indirect calls, method expressions, implicit generic instantiations, variadic functions, and bodies outside the admitted typed source are not summarized.

The exported `OpenSession` function and the `DialTCP` → `OpenSession` call are explicitly outside A1. A1 may not discharge the connection handoff at that exported edge. Concrete owner fields/readers and their later effects remain B. A1 also refuses transfer of a `net.Listener.Accept` result through a helper; it does not relabel the returned `net.Conn` as a listener or claim a new acquisition grant. Existing direct `Accept` analysis remains unchanged, and any derived accepted-connection semantics through a helper are deferred to A2. Captures, goroutines, `defer`, `t.Cleanup`, and helper-mediated adapters remain outside A1 and require separately reviewed A2 work. A1 cannot make the Board VM SDK scan pass.

## 2. Complete source and caller-use inventory

Before any precision discharge, the analyzer must build a complete `go/types` object-use inventory for every eligible helper candidate across all admitted files and active build contexts. The inventory is not restricted to reachable code or observed network callsites. It includes:

- every identifier in `types.Info.Uses` that refers to the candidate function object, including references in dead or otherwise unreachable function bodies;
- direct call expressions, function values, assignments, arguments, returns, package variable initializers, and package `init` bodies;
- production source, internal `_test.go` source type-checked with its production package, and external test packages type-checked in their own package context;
- every source-present callsite in the owner scope and in the other source scope, with test findings still owned by the test manifest.

Build constraints and Go package rules are honored. Mutually exclusive contexts are checked separately. A missing source, failed type check, unresolved object use, or incomplete package/test context prevents precision discharge for the affected candidate. Dead code is inventoried even if it does not execute.

Each object use must be classified by exact AST node and exact `types.Object`, not by spelling or line number. The only summarized caller use is the direct `*ast.Ident` call shape described in §1. A reference used as a function value, passed as a value, stored, returned, or called indirectly is an unsupported use and remains coarse. If a private production helper is referenced as a function value from an internal test, that test-scope use remains coarse; a production summary cannot lend facts to it. A1 never unions production and test findings or declarations.

A complete caller inventory must exist before the analyzer discharges any one use. One unsupported, unenumerated, or cross-scope use blocks only the affected origin/use path from precision discharge, but the finding remains visible in its owning scope. A partial inventory cannot be treated as a complete call graph.

### 2.1. Internal-test source intake completeness

The object-use inventory depends on knowing every `_test.go` source candidate that belongs to the selected build context, including whether the file is an internal or external test package. A test file that cannot be safely admitted is not evidence that the missing file had no reference to a private production helper.

For the directory snapshot used by source intake, the test source inventory is incomplete if an entry ending in `_test.go` cannot be safely established as either a build-context-excluded file or a successfully admitted, parsed source file. This includes a candidate file that is non-regular or unreadable, exceeds an admission limit, fails build-context matching, fails parsing, or has a package clause that cannot be established as the production package or its conventional external-test package. A successfully read file that the selected Go build context explicitly excludes is a complete exclusion and does not make the inventory incomplete. The failure remains owned by the test scope and is reported through the existing test `ParseErrors` or type-check error channel.

If internal-test source intake is incomplete, the analyzer cannot prove that the production helper caller inventory is complete. It must mark production A1 helper inventory incomplete, emit the stable production error `internal test source inventory is incomplete; private helper precision is disabled`, and leave affected production helper edges coarse. It may still report findings from surviving, successfully parsed sources and must preserve ordinary scope errors and findings. A broader manifest cannot authorize the unknown edge. The tests scope remains nonpassing through its existing source-intake error.

Cross-scope inventory must process every available typed context whenever production declarations are available, even when a test type-check context is incomplete or another test type error is present. An incomplete internal context makes the production caller inventory incomplete; an external context cannot bind private production objects and does not create cross-scope authority. Partial `types.Info` may support findings for source uses it resolves, but it cannot set the production inventory-complete bit. Do not skip the production completeness gate because the test type-check error list is nonempty.

This check is independent of the export-bundle digest. A newly added malformed `_test.go` file can be omitted from parsed source snapshots and leave a previously prepared bundle's digest unchanged; the actual scoped analyzer must still refuse A1 precision based on intake completeness.

## 3. Exact origin tokens and use obligations

An acquisition is represented by a stable origin token with all of these fields:

`(scope, source-file identity, acquisition byte offset, handle kind, action, exact target, result ordinal)`

For example, a `DialContext` returning `(net.Conn, error)` produces a connection token for result ordinal 0, retaining the exact dial site and target. `net.Listener.Accept` keeps the existing BVM11j direct-operation behavior; A1 does not mint a listener token for its returned `net.Conn` or transfer that result through a helper. Function name, local identifier, line number, package name, or inferred helper identity alone is never an origin token.

A summary is parametric over exact incoming tokens. For every eligible function parameter and result position it records which input token may flow there and which already recognized local operation uses it. A direct call applies that one cached summary to each callsite's tokens; it does not specialize or cache by helper name. Distinct acquisitions remain distinct tokens through branches and helper calls. The analysis may retain a finite set of distinct token possibilities at a merge, but it must never collapse them into a wildcard, replace them with a common helper name, drop one token, or use one token to hide an unsupported use of another. If any possible value has unknown origin, the affected operation remains coarse.

Each candidate token/use pair creates a specific AST-use obligation, identified by token plus source file and byte offset of the use. The analyzer may discharge that obligation only after:

1. the complete function-object caller inventory is available;
2. all callers have been classified, including value uses and cross-scope references;
3. every data-flow use of that token within each participating body has been classified; and
4. the exact operation or direct helper edge is supported by A1 and existing BVM11j rules.

The analyzer must not erase findings with line, file-range, capability-category, or helper-name filters. It may remove only the exact coarse finding/use obligation that corresponds to the proven token and AST node. Other findings at the same line, in the same function, or for another token remain. Unknown helper effects, hidden acquisitions, and unmodeled escapes remain reportable.

A summary inspects the complete body and every branch. Storing a tracked handle in a package variable, field, aggregate, pointer, or unknown alias; passing it to an unknown/exported callee; taking its address; or returning it to public/unenumerated code keeps that path coarse. A caller parameter by itself is not a network acquisition and gains authority only when the caller supplies an exact proven token. A helper that performs its own recognized dial/listen operation emits its own finding at that exact operation; the input token cannot absorb or conceal it.

Direct calls to the network-handle methods already recognized by BVM11j remain governed by those existing rules when their receiver origin is proven. A1 does not summarize methods or owner lifetimes. It also preserves existing direct standard-library adapter behavior from BVM11j unchanged. If an adapter receives a handle only through an A1 helper parameter/result and the existing analyzer cannot prove that adapter use, the helper-mediated adapter remains coarse. A1 adds no adapter summary or name-only adapter grant.

## 4. Acyclic graph, exact counters, and limits

A1 builds an acyclic graph of eligible direct callsites per source scope. Each typed function receives at most one source-derived summary per scope; the implementation must not recursively expand call strings or silently widen summary context. Any recursive strongly connected component that carries a token is outside A1 and retains a coarse finding.

Every counter uses a deterministic key and a unit weight:

| Counter | Counted unit and deduplication key |
|---|---|
| Summary bodies | One per distinct eligible `*types.Func` body entered into the token-reachable summary graph, keyed by `(scope, package path, function source file, function declaration byte offset)`. Repeated callsites do not recount a body. |
| Caller inventory | One per source identifier referring to a candidate `*types.Func`, keyed by `(typed source context, normalized file path, identifier byte offset, function object identity)`. This includes direct calls and all value/unsupported uses, including dead code and other test contexts. |
| Direct helper callsites | One per eligible direct `CallExpr` whose `Fun` is the exact identifier use of the candidate object, keyed by `(scope, normalized file path, CallExpr byte offset, function object identity)`. |
| Tracked object uses | One per syntactic use of a tracked handle variable/result object in a summarized body, keyed by `(scope, function object identity, variable object identity, normalized file path, identifier byte offset)`. Repeated possible origin tokens at one identifier do not recount this counter. |
| Tracked slots | One per distinct tracked storage location, keyed by `(scope, function object identity, variable object identity)` for a typed parameter, local, or result variable. An unsupported temporary/heap location is a refusal, not a free slot. Origin multiplicity does not merge slot identity. |
| Forwarding hops | One per cross-function transfer of one origin token: actual argument to callee formal is one hop; callee result position to caller result/assignment is one hop. A helper call that accepts and returns the same handle therefore costs two hops along that token path. Count the maximum path depth for each token, not the number of alternative branches. |
| Transfer work | One unit per AST node visited inside an entered summary body; one per caller-inventory identifier classified; one per direct callsite classified; one per tracked-object-use entry classified; one per `(origin token, AST-use obligation)` transfer fact processed; and one per origin-token creation at a recognized acquisition result. If one AST node meets multiple categories, each category contributes its stated unit. |

The independent hard limits are:

| Resource, per scope (except per-body slots) | Limit | Exhaustion behavior |
|---|---:|---|
| Summary bodies | 128 | Keep affected findings coarse; emit deterministic nonpassing budget diagnostic |
| Caller inventory entries | 4,096 | Same |
| Direct helper callsites | 512 | Same |
| Tracked object uses | 4,096 | Same |
| Tracked slots in one body | 32 | Same |
| Forwarding hops on one token path | 8 | Same |
| Transfer work units | 65,536 | Same |

Counters are per scope and reset between production and tests. A budget diagnostic names the counter, observed limit crossing, owning scope, and deterministic source location. The analyzer may not truncate a caller inventory or summary graph and then return a passing result. It must count with checked/saturating arithmetic so integer overflow cannot wrap below a limit.

The public API and CLI expose each scope's detected capabilities and violations in one canonical order. Production precedes tests. Within a scope, order by `(normalized relative source path, physical byte offset, semantic tie key)`. Normalize a source path to slash-separated relative form under the analyzed package. Obtain the byte offset from the source file's `token.File` and physical position; a Go `//line` directive must not change it. The semantic tie key is `(violation code, capability-or-banned-kind, evidence-or-construct, origin tuple, A1 role/ordinal)`. The origin tuple is the complete acquisition token from §3 when present, otherwise the empty tuple; the empty tuple sorts before a present tuple by lexicographic prefix. Order string fields lexicographically by their UTF-8 bytes and integer fields numerically. Sort the actual public `Violation` sequence once by the complete key so CAP001 and CAP002 entries are interleaved by source position rather than emitted in separate blocks. The `Detected` sequence uses the same source key and its corresponding capability/evidence fields.

This is presentation ordering only. It must not alter acquisition token contents, per-use proof identity, scope ownership, finding classification, or the finding multiset. Dedupe may remove only duplicate reports for the same physical AST event and semantic finding; it must not key on file and line alone. Distinct AST uses remain distinct even when they share a source line or render to otherwise identical text. The stable offset and semantic key determine their order without merging their provenance. The literal ordering fixture must include same-line repeated receiver calls like the occurrence-index boundary source and assert their full AST-event multiplicity, so an order change cannot silently preserve an earlier line-based collapse.

Each counter needs a boundary fixture at its exact limit and an independent +1 fixture. The fixture for one counter must keep every other counter below its limit so no other budget triggers first. In particular, caller-inventory +1 uses many references to one candidate function without many bodies/call expressions; direct-callsite +1 reuses a small number of bodies; object-use +1 uses repeated handle uses in one body; slot +1 creates distinct locals; hop +1 adds exactly one boundary transfer; work +1 uses unrelated AST nodes within a participating body while all cardinality limits remain below; body +1 uses distinct eligible bodies with small remaining counts. The test harness should synthesize these sources from the normative keys, assert the exact counter diagnostic, and assert that the owning scope is nonpassing.

The seven counters above remain the complete normative §4 work counters: this section does not change their keys, units, weights, limits, boundary fixtures, or diagnostics. Separately, the implementation may retain token sets at typed storage slots while solving the finite origin equations. That scratch state has its own deterministic storage safety cap:

| Resource, per source scope | Limit | Exhaustion behavior |
|---|---:|---|
| Unique origin-state storage entries | 65,536 | Refuse before inserting entry 65,537; discard all A1 proofs for the affected scope, retain BVM11j findings, and emit one deterministic nonpassing `origin-state storage` diagnostic. The scope verdict is unknown/refused even if the remaining legacy findings would otherwise be empty. |

One origin-state entry is the unique pair `(source scope, active typed source context, storage-slot identity, complete acquisition token)`. A slot is checker-local object identity; the deterministic diagnostic key includes scope, typed context, package path, normalized source path, declaration byte offset, object kind, and parameter/result ordinal when applicable. Never equate checker objects from separate `types.Check` contexts. The complete acquisition token is the §3 tuple; distinct acquisition sites remain distinct entries even when kind, action, and target match.

Production and test scopes have separate caps. All active type-check contexts contributing to one source scope share that scope's cap, but their checker-local slots remain distinct keys. The cap resets only between independently analyzed source scopes, never between functions, callers, fixed-point iterations, or type-check contexts. Count a pair only on its first admission, before inserting or copying it into per-slot state. Repeated visits to a pair and depth-only improvements do not count again. A may-unknown fact has no acquisition token and creates no pair, but it still blocks every affected proof from discharging. Forwarding depth remains governed only by the existing per-token maximum-path counter. Use checked/saturating arithmetic.

On attempted entry 65,537, refuse before any storage mutation, retain at most 65,536 entries, discard every partially published A1 receiver, argument, and result proof for the affected scope, and emit exactly one deterministic `origin-state storage` diagnostic naming the observed attempted count, limit, scope, typed context, and canonical slot/token key. Do not report this as Transfer work or any other §4 budget. The diagnostic itself makes the scope nonpassing/unknown even when legacy findings are empty. Production and test findings remain separate.

### 4.1. Result-occurrence index storage

The result-use index is separate scratch storage and is not one of the seven normative §4 counters or the §4 origin-state storage cap. It has a distinct per-source-scope bound of 65,536 admitted result-occurrence entries. This cap applies only to the bounded index used to prove local destinations of summarized helper results; it does not redefine Transfer work or any normative counter.

One result-occurrence entry is one logical occurrence associated with a typed object that is a candidate helper-result destination: (a) each exact `types.Info.Uses` identifier for that object in an admitted source file, including an identifier that also serves as an assignment left-hand side when it has a `Uses` entry; and (b) each indexed declaration or assignment destination write for that object, including a write represented by a count rather than a retained AST pointer. Distinct read and write roles at the same source offset count separately. Only destination objects admitted by the existing result-use index are counted; this cap does not add helper candidates or expand supported write forms. Any currently recognized `IncDecStmt` destination is counted as a write. A may-unknown fact does not create a result-occurrence entry.

Entries are counted independently for each production or test source scope, once when the index is built for that scope. Internal and external test type-check contexts contribute to the tests-scope bound, but checker-local objects and occurrences remain context-distinct. The key for ordering and diagnostics is `(source scope, typed context, normalized physical source path, byte offset, object declaration package path, object declaration path, object declaration byte offset, object kind, parameter/result ordinal, read-or-write role)`. Use deterministic traversal: normalized physical paths in lexical order, AST source order, assignment left-hand sides in ordinal order, and each identifier read at its AST position. Map iteration must not select the crossing entry. A Go `//line` directive does not change physical path or byte offset for this key.

At most 65,536 entries may be retained. Before adding entry 65,537, stop indexing, emit one deterministic nonpassing `result-occurrence index storage` diagnostic with the attempted count, limit, scope, typed context, and canonical occurrence key, and disable every A1 proof for that affected scope. Preserve already recognized BVM11j acquisition and coarse findings. Do not set or report a normative counter as exceeded because of this refusal; do not call it Transfer work or origin-state storage. The refusal makes the affected scope nonpassing/unknown even if its legacy findings would otherwise be empty. Production and test scopes remain separate.

The cap control must use a real typed program and the production classifier, not seeded occurrence maps. A bounded fixture contains one private identity helper from `net.Conn` to `net.Conn`, one recognized literal dial, and one direct local assignment of the returned handle. Keep the callsite and helper body fixed; place repeated receiver reads on the caller's result local, outside any summarized helper body. With one destination write and 65,535 exact `Uses` reads, the index admits exactly 65,536 entries and A1 discharges the helper result while retaining the dial finding. The +1 source adds one receiver read and must refuse before retaining entry 65,537, preserve the acquisition and coarse result use, emit exactly the named scratch diagnostic, and leave every normative counter within its limit. Fixture arithmetic and the actual classifier's occurrence count are independent assertions. Run the two fixtures sequentially with bounded memory. This control is independent of the origin-state storage boundary/+1 control and each must be tested without the other cap crossing first.

The origin-state storage fixture is independent of the seven normative counter fixtures. It must generate well-typed source and exercise the real acquisition-to-helper path through `classifyNetOperations`; it may not seed reachable objects, tokens, or flow maps manually. Its source arithmetic and the internal classifier's unique-pair count are separate oracles. A boundary package has one eligible private `consume(net.Conn)` helper with a recognized receiver operation and one noncandidate caller: 32,768 distinct literal `net.Dial` local acquisitions, 32,767 distinct local aliases, and one helper formal receiving one token produce exactly 65,536 unique slot/token pairs. Each generated local is used so the typed source retains it. The +1 package adds one more distinct alias of an existing token and produces an attempted count of 65,537 without adding a body, caller reference, helper callsite, summary slot, or forwarding hop. Both packages must type-check successfully; use same-target literals if needed because the acquisition byte offset distinguishes tokens. The boundary must discharge the helper argument and retain the acquisition findings. At +1, no A1 proof for that scope may discharge, the helper use remains coarse, the acquisition findings remain, and the named storage diagnostic appears exactly once. Assert all seven normative counters independently and keep each below its limit; keep any separately bounded result-use occurrence index below its own bound so it cannot mask this cap. Generate, compile/type-check, and analyze these two source programs sequentially with bounded memory.

The checked-in Go SDK snapshot has 46 production and 80 test function/method declarations. These whole-source counts bound the number of function bodies in those source scopes, but are not a claim about the summary graph. Before implementation freezes the limits, it must record actual relevant body, caller-inventory, direct-callsite, object-use, slot, hop, and work-unit counts from exact pinned source. Counts include dead functions and cross-scope references required by §2. If any candidate limit is insufficient, amend this table before implementation; do not silently raise limits.

## 5. Acceptance matrix

Fixtures must run through the real analyzer API and CLI with a newly prepared, qualified offline export bundle bound to the exact source, toolchain, and build context. One such bundle may be shared prospectively across analyzer-only baseline and mutant variants for the same immutable target and compiler context. Before every analyzer invocation, the normal complete bundle validation must independently succeed against that invocation’s exact target snapshot, compiler context, and producer identity; bundle bytes and their recorded source/tool/context hashes must remain unchanged. Sharing is forbidden across any target-source, package-input, toolchain, build-context, or producer-identity change. The analyzer variant is the only permitted difference between these invocations. This rule applies only to runs performed after this clarification is committed: it does not retroactively qualify or relabel earlier runs. Previously sealed expected-finding ledgers remain eligible for a replay only when their immutable target/context identity and complete per-scope expectations exactly match the newly qualified bundle; the replay must still retain fresh per-invocation validation and raw invocation evidence. An intentionally post-preparation source mutation is an invalidation control, not an analyzer-only reuse case. Production and test verdicts have separate expected findings and manifests. Tests prove analyzer facts; a broader manifest cannot convert an unknown finding into a pass.

Required positive cases:

0. At the internal analysis API, assert exact per-use origin tuples independently of the final finding list. A typed fixture has two proven acquisition tokens with different targets, two tracked formals, and two result positions. Assert the tuple `(origin token, helper object, parameter/result ordinal, exact AST-use key)` for every path. A separate fixture-source mutant swaps the two returned positions or swaps which target token reaches each result; it must fail this oracle even if the acquisition-finding multiset itself remains present.
1. A literal-target recognized acquisition is passed through a direct typed identifier call to an eligible private helper; the origin token retains the original site, action, kind, result ordinal, and exact target.
2. An eligible private helper returns an incoming tracked handle in a known result position to an enumerated direct same-scope caller; the caller's supported operation preserves that token and the acquisition finding remains visible.
3. Two or more distinct acquisition tokens flow through the same helper. Each remains separately visible with its exact target and site; no token or unsupported-use obligation is lost at a branch or argument join.
4. An existing direct standard-library adapter case keeps its BVM11j behavior. A helper-mediated adapter case remains coarse in A1.
5. A production helper and test helper with the same spelling remain independent. An internal test's function-value reference to a private production helper remains a test-scope coarse finding.
6. A helper referenced only from dead source is still in the complete object-use inventory. If that reference is a function value or unknown use, the candidate is not precision-discharged.
7. A direct `net.Listener.Accept` case preserves its existing BVM11j result/operation classification; passing the accepted `net.Conn` to an A1 helper remains coarse and does not create a listener token or a new acquisition grant.
8. An ordering fixture creates files in an order different from their normalized path order, with findings in both production and tests and two distinct network uses on one physical line. Assert the exact API detection sequence, including physical byte offsets and repeated same-line entries, and the literal public CLI detection and globally ordered violation lines. Separate fresh CLI processes on the unchanged target must produce byte-identical output while retaining the same full per-scope finding multiset. The source-derived expectation records repeated same-line AST events individually even if their rendered lines are identical.

Required source/metadata refusal controls assert the named coarse/refusal finding rather than merely a parse error:

- change an eligible helper body to dial or listen; the new acquisition is reported independently;
- add an unknown/exported callee, a function value, an indirect call, a package initializer use, or a dead-code value use;
- return a raw handle from exported `OpenSession` or another exported/unbounded function; the `DialTCP` → `OpenSession` edge stays coarse in A1;
- supply a caller-owned raw connection with no acquisition token, mix a proven token with an unknown origin, or leave an external/internal test caller unclassified;
- mutate a handle through reassignment, assignment-form range, address-taking, field/package/aggregate storage, pointer alias, or unknown callback;
- add a generic helper invoked with implicit type arguments, a variadic helper, a selector call, function-value call, method call, interface dispatch, or a recursive SCC;
- put a private helper function value in a different scope; the test finding remains coarse and is not hidden by production analysis;
- add a `bufio`, `io.Copy`, `ReaderFrom`, `WriterTo`, or arbitrary `io.Reader`/`io.Writer` use mediated through a helper; it remains coarse while existing direct-adapter behavior is unchanged;
- exceed every budget by one and observe the deterministic nonpassing diagnostic;
- change a manifest so a test declaration cannot satisfy production, and vice versa.

The implementation must also carry independently reviewed analyzer-source mutants through the same real tests and CLI. Each mutant has an immutable source tree, tool binary, pre-execution binary hash, driver/argv, and raw output/status. Required analyzer-source mutants include:

1. Inventory only reachable direct calls, omitting a dead function, function-value use, initializer, or test-package reference; a named completeness assertion must fail.
2. Key origins by function or local name instead of the full acquisition token; two distinct acquisition sites then collide and a named token-preservation assertion must fail.
3. Filter coarse findings by line/file range instead of discharging one AST-use obligation; a fixture with a valid and invalid use on one line must retain the invalid finding.
4. Drop an unsupported use or callee effect while composing a summary; a named unknown-escape/refusal assertion must fail.
5. Admit exported `OpenSession`, implicit generic calls, or variadic helpers; a named out-of-scope control must fail.
6. Merge production/test summaries or discharge a cross-scope function-value use; the test-specific coarse assertion must fail.
7. Treat recursion or budget exhaustion as a partial passing graph; named SCC and +1 budget assertions must fail.
8. Extend helper summaries to adapters without modeling their full effects, or remove the legacy direct-adapter rule; separate positive-direct and negative-mediated adapter assertions must fail.
9. Mutate the analyzer return-position mapping so result ordinal 0 is reported as 1 and ordinal 1 as 0. Run the unchanged valid two-formal/two-result fixture against its unchanged independent expected per-use origin tuples; the named tuple oracle must fail even when the CLI acquisition-finding multisets are identical. This analyzer-source mutant is separate from the fixture-source swap control in positive case 0.
10. Replace the canonical path/physical-offset comparator with a wrong-order comparator or bypass sorting. The unchanged literal ordering fixture must fail at the named API sequence and public line-order oracle while its complete per-scope detection multiset remains unchanged.

The A1 analyzer change must rerun analyzer build, vet, tests, race, measured coverage, actual real-CLI checks, fresh export producer/source binding, and no-network process trace. At the internal API, assert per-use origin tuples independently of retained acquisition findings. Separately assert the real CLI's production and test detected-finding multisets, exit codes, and coarse diagnostics; a successful internal tuple assertion cannot substitute for the CLI oracle, and a CLI acquisition multiset cannot substitute for the per-use tuple oracle. Use one freshly produced, source/context-bound export bundle for each immutable target/compiler context; it may be shared only across analyzer-only variants under the validation rule above. No A1 source, generated binary, build dependency, or CI/adoption gate is added to the frozen analyzer component #20918. Each scope reports its own verdict. The SDK's exported `OpenSession`, owner fields, readers, callback captures, Accept-result handoffs, and helper-mediated adapters are expected to leave findings after A1. No SDK adoption or scanner PASS is implied until separately reviewed A2 and B work and a fresh exact-source all-scope scan meets its acceptance criteria without manifest broadening.

## 6. Calibration against the Board VM SDK

The currently retained SDK analyzer hold is under `go-sdk-next-delivery-plan/analyzer-hold.md` and is bound to earlier source `df88eb330506054cd30452015aad01de3ddd5d7b`. Its key facts and limits for A1 are:

- Production: `DialTCP` calls `net.Dialer.DialContext` at `session.go:112`, then passes the connection to exported `OpenSession` at `session.go:116`. Because the callee is exported, that edge is explicitly outside A1 and remains coarse. `OpenSession` retains the connection in `Session.transport`, constructs a `bufio.Reader`, and returns an owner whose later methods use those fields. These are B owner/lifetime effects.
- Tests: an accepted connection is passed to `serveTestBoard` at `session_test.go:723`; the helper creates `bufio.NewReader` and performs stream I/O. `listenLoopback` returns a listener and registers cleanup. Listener/connection values also cross goroutine and cleanup closures. A1 does not summarize those adapters/captures, so the test-scope diagnostics remain coarse.
- The current SDK snapshot has 46 production and 80 test function/method declarations. These counts calibrate only the candidate body ceiling; the actual reachable callsite/object-use/work counters must be measured before implementation.

A1 is a checked precision foundation, not a way to turn the existing analyzer hold green. Keep the frozen #20918 analyzer and the SDK source separate. Do not broaden manifests, bypass unknown-origin findings, claim a complete pointer analysis, or infer universal security from these finite controls.
