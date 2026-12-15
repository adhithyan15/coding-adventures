# KILN13 — Native snapshot to KILN02 action mapping

Status: builtin-only pure mapper implemented; application activation remains separate. This specification does not activate a cache consumer or runtime behavior.

## Contract

Map one phase of an existing typed native capture to one KILN02 schema-1 32-byte action key. Exact admitted profile/schema/platform are `linux-amd64-static-owned-snapshot/1`, `kiln.native-snapshot.v1`, and `linux/amd64`; phases are `build`, `test`. KILN02 schema 1, existing API, vectors and semantics 0/1/2 remain unchanged. Semantics 3 is unavailable until the amendment is accepted. Output is audit mapping only; snapshot SHA is never an action key and mapping never authorizes cache lookup, restore, execution skip, site/Warrant/release/package activation or all-host support.

API: `MapNativeAction(prepared *nativecapture.Prepared, products []nativecapture.ProductInput, phase string) ([32]byte,error)`. Call the existing `prepared.Complete(products)` exactly once. Obtain every fact solely from its returned `Snapshot` and canonical snapshot/receipt bytes. There is no external expected-digest input and no snapshot-digest comparison: this API does not bind a receipt to an external request. No JSON loader, invented assertion struct, new accessor, retained raw plan, or re-read/reconstruction of discarded bytes. `Prepare` has already established plan/source/step joins; `Complete` validates product membership, path, identity and mode joins. The mapper itself only validates returned closed snapshot structure and eligibility below. It does not claim to reobserve/rederive original source bytes, raw argv/cwd/config, staged executable bytes, filesystem modes, or host truth. The producer acquired those facts; they remain trusted producer assertions.

## Eligibility (both phases, before either key)

Require exact closed schema/profile/platform, two phases in build-then-test order, valid target/package, and successful existing `Prepare`/`Complete`. Check the complete returned snapshot: declared tools and snapshot tools are empty; every step in both phases is kind `builtin`; builtin `action` and `configuration` are absent; no unknown variant/field, duplicate, missing/extra relationship, malformed identity, inconsistent count, noncanonical value or budget overflow. Refuse all tool-bearing plans and steps. Empty tools does not prove ambient tooling closure.

For each phase, its `source_inputs` exactly matches that phase's plan input paths and each path joins to one `Snapshot.source_files` row. Mode comes from that selected phase's `source_inputs` row, which KILN11 records from the initial creation descriptor. Product rows come from `Snapshot.phases[1].product_inputs`; their mode is the actual initial test-copy creation mode, while digest/size identify the retained original product. They must join one-to-one with KILN11 declared outputs and `Complete`-validated retained product set. Build has no products. Do not infer actual mode from requested/repository mode. `Inputs` and `Reads` use `Exec=1` iff mode & 0111 != 0; recipe also binds full mode integer 0..4095. Test keys bind original product bytes, not writable copies and not the build key.

Eligibility on the nonselected phase is still checked in full for tool-free shape and valid joins. Only selected phase source rows/steps enter that phase's recipe; test products enter test recipe only. Because `expanded_plan` is shared, any change to a step or either phase path list changes both keys. A source-content digest change affects every phase whose Inputs contains that path: build-source paths also occur in test, so shared/build-source content changes affect both keys; test-only source-content changes affect test only. Phase-specific captured source mode or step cwd changes affect only that phase when `expanded_plan` is unchanged. Effective argv is fixed by the plan, so a valid argv change requires a plan change and affects both keys. Test product identity or initial test-copy mode changes affect only test. Nonselected phase captured facts are eligibility-checked and otherwise excluded from the selected recipe.

## Mapping fields

| KILN02 field | Semantics-3 value |
|---|---|
| semantics | 3 |
| OS/Arch | linux/x64 |
| HostImageID | nil |
| Target/Phase | snapshot target; requested build or test |
| Recipe | canonical descriptor below, including final LF |
| Inputs | selected phase source file rows, bytewise path order, KindFile, Exec from initial mode, SHA-256 of original frozen bytes |
| Reads | build empty; test exact retained original product rows, bytewise path order, KindFile, Exec from actual initial test-copy mode, SHA-256 of original product bytes |
| Consumed, Tools, Env | empty; no upstream key, tool tag, or environment claim |

Every action digest is 32 bytes decoded from lowercase SHA-256. Existing action-key `Validate` and `Key` are authoritative.

## Closed recipe descriptor

Exact compact JSON fields/order:

`{"schema":1,"profile":"linux-amd64-static-owned-snapshot/1","platform":{"os":"linux","arch":"amd64"},"package":"…","target":"…","expanded_plan":{"size":N,"sha256":"…"},"frozen_build":{"size":N,"sha256":"…"},"runner":{"size":N,"sha256":"…","mode":320},"phase":"build|test","source_inputs":[{"path":"…","size":N,"sha256":"…","mode":M}],"products":[{"path":"…","size":N,"sha256":"…","mode":M}],"steps":[{"index":N,"kind":"builtin","name":"…","argv":{"size":N,"sha256":"…"},"cwd":{"size":N,"sha256":"…"}}]}`

For build, `products=[]`; for test, products are exactly snapshot test `product_inputs`. `expanded_plan` identity is exact KILN11 canonical closed projection bytes. `frozen_build` identity is held raw BUILD bytes, selected or not. `runner` is staged runner identity/mode from snapshot. Step `argv` and `cwd` identities are copied from validated `Snapshot.phases[i].steps[j].argv` and `.cwd`; Prepared does not retain raw argv/cwd, so mapper does not claim raw-value reconstruction or handoff re-comparison. Their connection to the admitted plan/handoff was established during KILN11 `Prepare`/producer capture. `argv` identity covers canonical effective array `[step.Name]+step.Argv`; cwd hashes exact absolute path UTF-8 bytes. Builtin action/configuration are absent; any present value refuses. Source and product sizes/digests/full modes appear here; KILN02 entries bind path, digest and execute-bit meaning. Exact identity and mode values must match the typed snapshot rows. This descriptor deliberately excludes entire completed snapshot, unselected phase source modes/steps, outputs as a separate future set, and snapshot digest.

Canonical bytes: the rules in this paragraph are the sole normative recipe-encoding algorithm. They match the existing KILN11 canonical JSON encoder rules in `nativecapture/encoding.go` lines 32–71; when a KILN11 identity is reused, its bytes must match this algorithm byte-for-byte: valid UTF-8, compact JSON, no BOM/spaces, exact listed field order, one final LF; preserve UTF-8 without normalization; quote/backslash and short control escapes, lowercase `\\u00xx` other controls, lowercase escapes U+2028/U+2029, leave `/ < > &` unescaped and other non-ASCII literal; unsigned decimal integers in [0, 2^63−1] without leading zeros (reject values outside this range before encoding); arrays explicit including empty; no null, duplicate/unknown keys, floats or alternate spellings. Any nested identity object orders `size`, `sha256`. KILN11's existing canonical encoder's output rules are required to match this byte definition. No generic hash framework.

## Bounds and allocation ordering

KILN11 `Prepare`/`Complete` retain their existing bounded copies and preflight (snapshot <=192 KiB, receipt <=256 KiB, plan+argv docs <=16 MiB; sources <=4096, 16 MiB/file, 256 MiB total; outputs <=256, 256-byte paths, 16 MiB/file, 64 MiB total; steps <=256; argv operand <=1 MiB and <=65536 strings). Mapper does not increase these. Empty products may be nil or zero-length when Complete accepts the declared empty set; JSON-facing KILN11 arrays remain explicit `[]`. There is no JSON decoder in this mapper, so unknown-field refusal belongs to KILN11 canonical receipt consumers, not a nonexistent mapper parser.

Additional exact encoded budgets: recipe R includes final LF and must be <=256 KiB; KILN02 preimage P must be <=1 MiB; checked `R+P <=1 MiB`. Compute R from exact canonical JSON escaped lengths before allocating recipe. Compute P from KILN02 framing exactly before invoking `Preimage`/`Key`, with checked u64 arithmetic:

For this fixed action shape, exact `P = 244 + lenUTF8(target) + lenUTF8(phase) + R + Σinputs(50+lenUTF8(path)) + Σreads(50+lenUTF8(path))`. This is the expanded KILN02 framing formula: fixed 244 counts `str("kiln-key")`, schema and semantics u64s; all nine `str(sectionName)` frames; platform values; host nil tag; action strings; recipe frame; two file-list count u64s; and the three empty consumed/tools/env section names plus count u64s. Each file row contributes `8+pathBytes+1 kind+1 exec+8 digestLength+32 digestBytes = 50+pathBytes`. Equivalently compute from KILN02 §3 framing and `action-key/key.go` `putStr`/`putU64`/`putBytes` layout; do not allocate `Preimage` to measure it. Section order is platform, host, action, recipe, inputs, reads, consumed, tools, env. For empty file lists target `t`, phase `build`, `P=250+R`.

Perform counts, exact escaped-size arithmetic, path/name/operand bounds, R/P limits, checked total, and row count caps before constructing the descriptor or action digest copies. Then allocate at most R bytes for recipe; action rows are <=4096 Inputs and <=256 Reads, each digest copy exactly 32 bytes; call `Key` only after exact P calculation. `Key` constructs a preimage whose logical length is exactly P; Go slice capacity, headers, allocator/runtime overhead are outside the encoded-byte budget. No separate preimage is retained by mapper. The encoded R/P budgets do not claim a total Go heap/RSS bound: structs, slice headers/capacity, allocator metadata, caller-owned input/Complete buffers, Go runtime overhead are outside the encoded-byte budget. Those allocations remain bounded by the named row/string/byte limits; do not advertise a numeric scratch or total-memory cap.

## Synthetic pure vector

The repository acceptance vector is the complete JSON object in [KILN13-native-action-mapping-example-vector.json](KILN13-native-action-mapping-example-vector.json), committed with this specification. The fixture is normative for the descriptor, preimage and key bytes. Its synthetic typed facts are: Plan schema 1/status `unresolved-structural`/package `p`/target `t`; empty top-level inputs, outputs, tools; build phase with empty dependencies/inputs/outputs/steps; test phase depending on `t:build`, empty inputs/outputs and one builtin `mkdir` step with operand `x`; Facts have frozen BUILD empty, runner bytes `r` (size 1, mode 320), no source files/tools, build phase no steps, test step zero with effective argv `mkdir,x`, cwd `/example`, action empty and configuration nil; products empty. This is a synthetic pure typed-validator fixture, not evidence of native execution, static ELF qualification, host observation, producer truth, or cache qualification. The vector contains actual calculated descriptor bytes, identities, KILN02 preimage and key; it has no symbolic placeholders.

## Acceptance

Before implementation: independent contract review; commit KILN02 amendment and KILN13 together. Preserve all old vectors. Add semantics-3 vector(s) exactly matching the companion fixture; verify preimage formula against KILN02 framing; verify phase isolation, source/product mode and digest behavior, absence of external snapshot-SHA binding, unknown/malformed joins, tool/config refusal, canonical escaping, exact budget limits and overflow refusal, no alias retention. Native acquisition checks remain separate and must test source capture before copies and original product association before test mutation. No cache lookup/skip tests imply authority.

## Separate request-audit contract

[KILN14](KILN14-native-request-audit.md) specifies a separately gated pure,
completion-time request-audit encoder. It does not change this mapper's API,
semantics-3 keys, existing receipt formats, or runtime/cache behavior. That
encoder is implemented as a pure producer; application and consumer activation
remain separate.
