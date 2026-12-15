# KILN14 — Native request audit receipt

Status: the pure producer encoder is implemented in `internal/nativeaction`. Application and consumer activation remain separate. This contract defines a pure producer audit receipt adjacent to KILN11/KILN13.

## Scope and references

This specification reuses [KILN11 — Native snapshot audit receipts](KILN11-native-snapshot-receipts.md), [KILN13 — Native action mapping](KILN13-native-action-mapping.md), and [KILN02 — Key encoding](KILN02-key-encoding.md). Its sole addition is a separately versioned, completion-time receipt associating explicit caller expectations with one coherent KILN11 completion and the two KILN13 phase keys.

This is a typed producer API, not a JSON consumer contract. It performs no filesystem, process, network, clock, environment, or host-service operation. It does not reconstruct raw argv/cwd/config, load a Snapshot as Prepared, create tool tags, or activate CLI/application/Python/CAS/cache/site/Warrant/SDK behavior. The receipt is an assertion by the producer and caller; it is not proof of truth, provenance, authentication, freshness, observation, cache authority, or execution-skip authority.

## API and single completion

Add `MakeNativeRequestReceipt(prepared *nativecapture.Prepared, products []nativecapture.ProductInput, expected Request) ([]byte, error)` in `internal/nativeaction`. It has no phase parameter and makes no prebuild promise. It describes exactly both phases after successful pure Prepared.Complete validation and says nothing about future execution. Successful completion here does not assert that native execution, mandatory tests, descendant quiescence or cleanup occurred. The caller supplies expected test products at call time.

The function calls `Prepared.Complete(products)` exactly once. It derives every output field, snapshot digest, phase projection, and action key from that one returned Snapshot, canonical standalone snapshot bytes, and original product association validated by Complete. It does not call MapNativeAction. A private helper in nativeaction may map already obtained completion data to phase projections and keys. Existing MapNativeAction retains its signature and behavior, calls Complete once on its existing valid path, and delegates to that helper. Keep nativecapture.Complete API, implementation, allocation behavior, legacy bytes, and vectors unchanged. No exported bridge, mutable completion bundle, Snapshot-to-Prepared conversion, second Complete, or import cycle.

Existing MapNativeAction error/precondition ordering is unchanged: invalid phase and nil Prepared short-circuit before Complete; a valid phase and nonnil Prepared invoke Complete once. Its old error behavior, key bytes, and goldens remain unchanged.

## Typed request and ownership

Use `nativecapture.Identity` directly (Size int64, SHA256 string). The API types are:
- `ExpectedSource{Path string, Identity nativecapture.Identity, Mode uint32}`
- `ExpectedProduct{Path string, Identity nativecapture.Identity, Mode uint32}`
- `ExpectedStep{Index uint32, Kind string, Name string, Argv nativecapture.Identity, Cwd nativecapture.Identity}`
- `Request{Package, Target string; ExpandedPlan, FrozenBuild, Runner nativecapture.Identity; RunnerMode uint32; BuildSources, TestSources []ExpectedSource; BuildSteps, TestSteps []ExpectedStep; TestProducts []ExpectedProduct}`

Caller owns and must keep the Request and products stable and exclusively unmodified for the synchronous call. The function retains no caller memory. Nil and zero-length slices are equivalent empty assertions and accepted only if their actual sets are empty; encoded arrays are always explicit `[]`.

Before comparison, copy, or serialization, reject negative identity sizes and enforce the existing KILN11 role limits: frozen BUILD <=1 MiB; expanded plan <=16 MiB; runner <=64 MiB and nonempty; argv identity <=16 MiB; cwd identity <=4096 bytes; source identity <=16 MiB each and <=256 MiB total across the unique captured source union; product identity <=16 MiB each and <=64 MiB total across the original test product set. SHA256 is exactly 64 lowercase hexadecimal characters. Compare admitted sizes as nonnegative int64 and hashes byte-for-byte; never narrow a uint64. Mode must be 0..4095 before comparison/cast; step index must be 0..255. Preserve existing KILN11 path, string, count, plan, and product admission limits; add no narrower package/path profile. Runner mode must equal admitted mode 320.

Expected values are caller assertions and must match captured facts exactly:
1. Package, Target, ExpandedPlan, FrozenBuild, Runner and RunnerMode match the corresponding Snapshot fields.
2. BuildSources and TestSources match each phase's SourceInputs positionally, including path and full mode. Each path joins exactly one Snapshot.SourceFiles row; identity matches that source row. The unique source union obeys the 4096 and 256 MiB aggregate limits without double-counting shared phase sources.
3. BuildSteps and TestSteps match the corresponding phase steps positionally, including index, kind, name, argv identity and cwd identity.
4. TestProducts match test phase ProductInputs and the original rows accepted by Complete positionally, including path, identity and initial test-copy mode. Products total at most 256 rows, 16 MiB each, 64 MiB aggregate; build products are empty.
5. Validate both phases and all KILN11 relationships, even if a corresponding expected list is empty. Require KILN11 schema/profile, Linux amd64, exactly phases build then test, zero tools, builtin steps only, valid joins and strict path ordering. Refuse any mismatch, omitted/extra/reordered expected row, unsupported tool, or non-builtin shape.

## Wire schema and canonical bytes

This specification introduces the request-audit schema `kiln.native-request-audit.v1`; it is distinct from the legacy native-run schemas. Draft proposal filenames/version numbers were not wire versions. Existing `kiln.native-run.v1`, `kiln.native-run.v2`, CLI behavior and fallback rules remain unchanged. No decoder is specified.

Emit one canonical compact UTF-8 JSON document, exactly one final LF, with closed field sets and order:
- Top level: `schema, profile, snapshot_sha256, request, phases`.
- schema is literal `kiln.native-request-audit.v1`; profile is `linux-amd64-static-owned-snapshot/1`.
- request: `package,target,expanded_plan,frozen_build,runner,runner_mode,build_sources,test_sources,build_steps,test_steps,test_products`.
- Identity: `size,sha256`.
- Source/product row: `path,size,sha256,mode`.
- Step row: `index,kind,name,argv,cwd`, with argv/cwd identity objects.
- phases is exactly two objects in build-then-test order. Each phase: `phase,snapshot_sha256,source_inputs,steps,products,action_key`. Phase names are literal build/test. source_inputs contain path,size,sha256,mode, with identity joined from Snapshot.SourceFiles and mode from that phase's SourceInputs. Steps use exact captured step identities. Build products are []; test products are the original retained product rows.
- snapshot_sha256 is lowercase SHA-256 of the canonical standalone KILN11 Snapshot bytes including its final LF; repeat it in each phase object.
- action_key is lowercase hex for the KILN02 semantics-3 action key computed using the exact KILN13 linux/x64 typed phase recipe.

Request is encoded only as nested members of the one output document; it has no separate document, LF, or byte budget. Apply KILN11 canonical encoding: valid UTF-8 preserved without Unicode normalization; quote/backslash escaping; short escapes for backspace, form feed, newline, carriage return, tab; lowercase `\u00xx` for other U+0000–U+001F controls; `\u2028` and `\u2029` for those code points; leave slash, <, >, &, and other valid non-ASCII literal. Compact JSON, no BOM or spaces, canonical nonnegative decimal integers, no null, arrays always explicit. No unknown/duplicate fields are possible through this typed producer API.

## Budgets, arithmetic, and refusal

Keep KILN11 bounds unchanged: canonical Snapshot <=192 KiB; legacy v2 receipt <=256 KiB; sources <=4096, 16 MiB/file, 256 MiB unique union total; products <=256, 256-byte paths, 16 MiB/file, 64 MiB total; steps <=256; argv operands <=1 MiB and <=65536 strings.

The complete new audit document, including its single final LF, is <=256 KiB. Compute exact canonical escaped byte length with checked arithmetic before allocating its output buffer. Refuse overflow and over-limit lengths before that allocation.

For EACH phase action key preserve KILN13 bounds and framing calculation. R is that phase's exact canonical recipe length including final LF; require R<=256 KiB. P is exact KILN02 preimage length:
`P = 244 + len(target UTF-8) + len(phase UTF-8) + R + Σinputs(50 + len(path UTF-8)) + Σreads(50 + len(path UTF-8))`.
Each row contributes 50 plus path bytes. Compute with checked unsigned arithmetic; require P<=1 MiB and checked R+P<=1 MiB. Preflight escaped R and all counts/sums before allocating recipe/key buffers. The per-phase R/P/R+P budgets are separate from the whole output document budget.

Complete performs its existing bounded Snapshot and legacy-receipt allocations before request comparison. No claim is made that a later request refusal precedes those existing allocations. After Complete: validate structure and caller expectations; preflight both phase keys and the entire output; then allocate new recipe/key/output buffers. Any error returns nil output and an error; never partial bytes. Encoded-byte budgets and existing count/field limits do not claim a total Go heap/RSS bound.

## Acceptance vectors and controls

The companion [KILN14 example vectors](KILN14-native-request-audit-example-vectors.json) is normative and must contain complete canonical output bytes and both phase-key derivations for (a) the existing minimal KILN13 typed fixture and (b) a nonempty source/original product/full-mode fixture. Each case includes expected Request and complete Snapshot facts, standalone canonical Snapshot bytes/length/SHA, each phase's complete recipe and KILN02 preimage bytes/length/SHA/key plus exact R/P/R+P, and whole output UTF-8, hex, length and SHA including LF. The fixtures are synthetic producer assertions, not native observation or proof. Preserve existing KILN11/KILN13 vectors by source identity; do not require runtime reruns.

The companion JSON container has fixture_schema `kiln.native-request-audit.example-vectors/1` and a cases array. In each case, receipt_bytes_hex is the full canonical output including its final LF; receipt_canonical_utf8 encodes the identical UTF-8 bytes, and receipt_size and receipt_sha256 must match those bytes. The snapshot and each phase recipe/preimage have their own explicit byte fields and identities. The typed_facts and caller_request entries are fixed, separately stated positive test assertions; an implementation must not derive a caller request from observed capture data. These data calculations are specification evidence, not execution or host qualification.

| Case | Receipt bytes | Receipt SHA-256 |
|---|---:|---|
| minimal | 1550 | c10a44c5f4421d2b41babe084888a224bf056c6983a1d6cda39c1be8386f7c0d |
| nonempty-executable-products | 2442 | 1e29e53856bba9a75f1eb6a3bc5bd8ae2435323b0c8fa9ef4a2dd61f9787ffa3 |

| Case / phase | R | P | R + P |
|---|---:|---:|---:|
| minimal / build | 503 | 753 | 1256 |
| minimal / test | 733 | 982 | 1715 |
| nonempty / build | 613 | 916 | 1529 |
| nonempty / test | 1069 | 1482 | 2551 |

Producer negative controls are typed-value cases: wrong package/target/plan/BUILD/runner/mode; wrong source/product/step identity; missing/extra/reordered expected rows; bad phase association; invalid UTF-8/hash; negative or role-over-limit identity; invalid mode/index; unsupported tool/non-builtin; checked arithmetic overflow; exact-limit and limit+1 lengths. Canonical structural/golden checks apply to encoder output. No JSON parser, unknown-field refusal, or caller-supplied output-digest check is part of this producer API.

## Compatibility and gate

KILN11 v1/v2 and KILN13 APIs, behavior, bytes, and goldens remain unchanged. KILN13 builtin-only Linux amd64 eligibility applies to both phases. No consumer, CLI, application, Python, CAS, cache, site, Warrant, SDK, host service, or native execution integration is included. Independent full normative/vector review and root acceptance are required before committing these specification files. Implementation requires a separate release after the reviewed specification is committed.

## Caller-owned expectation acquisition

The future caller's independent acquisition of the expected request, including atomic input/product seals, source provenance, exact bounds, state and error ordering, and separate activation requirements, is specified in [KILN15: Native request caller assertions](KILN15-native-request-caller-assertions.md). Existing KILN14 request comparison and producer behavior remain as specified here; this addition does not activate a CLI path or change current v1/v2 behavior.
