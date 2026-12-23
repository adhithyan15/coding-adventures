# BVM10b: Bounded gcov JSON report reader

This selected evidence-reader profile preserves BVM10 as a review map. ACCEPT covers format and context only, not authenticity, tool execution, source completeness, coverage, CWE exclusion or release qualification. Reader, controls and producer fixtures are UNRUN.

## Pure bytes and retained data

Use existing gzip/zlib and JSON libraries. The future decode_frame(bytes) returns a complete immutable JSON tree or a typed refusal. The future read_report(bytes, context) calls that same decoder, checks context, then schema and bindings. Neither opens report pathnames, launches tools, writes files, alters process-global parser policies or mutates foreign modules.

Keep complete original raw bytes for every result. Preserve every field, ordered array, repeated context, header, zero/unexecuted entry and exact integer. No deduplication, projection, percentage calculation or source exclusion. Keep compilation-unit and original C8/P/driver profiles separate.

Context is a closed record with exactly gcc_version, data_file, cwd, allowed_files and required_files. The first two are scalar-Unicode strings. cwd is exactly {present:false} or {present:true,value:scalar-Unicode-string}, with a bool tag. The two name fields are lists of unique scalar-Unicode string labels; required must be a subset of allowed. No defaults, missing or extra keys, wrong types, duplicate labels or surrogate strings are valid. Context is immutable and independently bound to the producer/source manifest, not a proof boolean. Allowed names permit records; required names demand presence. Report strings never grant filesystem authority.

## Framing and bounded parsing order

Limits are 262144 compressed bytes, 1048576 expanded bytes, depth 64 and 65536 value nodes. They are validation-profile limits, not Board VM API limits or a guarantee every valid GNU report fits. Expand one report at a time, in memory only.

Require bytes (INPUT_TYPE); compressed overflow gives RAW_LIMIT. A header shorter than ten bytes gives GZIP_TRUNCATED. Wrong magic, method other than 8 or reserved flag bits gives GZIP_HEADER. The established decoder handles legal optional headers, including FHCRC. Decode one member with an expanded cap-plus-one sentinel; overflow gives EXPANDED_LIMIT, never prefix acceptance. Other header/body/trailer integrity errors give GZIP_INTEGRITY without matching platform exception text. Require CRC32, ISIZE and EOF; missing EOF gives GZIP_TRUNCATED. A second member or any trailing/unconsumed data gives GZIP_TRAILING. Framing precedes UTF-8/JSON; overflow may stop before trailer validation.

Reject a leading UTF-8 BOM (UTF8_BOM), then invalid UTF-8 (UTF8_ENCODING). Parse one JSON value, with no trailing value. Nonfinite tokens give JSON_NONFINITE; decimal-point/exponent tokens, even 1.0 or 1e0, give JSON_NONINTEGER. Integer-token grammar is 0|[1-9][0-9]*|-[1-9][0-9]*; -0 gives JSON_INTEGER_TOKEN. Parse exact arbitrary-precision integers within host limits, never binary64. Do not change a process-global integer policy.

JSON failures follow decoder encounter order: numeric callbacks run left-to-right when encountered; duplicate decoded-key checks run at object close over pairs in order (JSON_DUPLICATE); syntax faults surface when recognized (JSON_SYNTAX). The first such event wins; later syntax does not necessarily outrank an earlier callback.

After parsing, scan all keys/string values for scalar Unicode (JSON_UNICODE for unpaired surrogates), then check maximum depth (JSON_DEPTH), then node count (JSON_NODES). Root depth/node count is one. Each array element/object value is one logical value node at parent depth plus one. Keys add no value node; empty containers count. Repeated/interned values count per occurrence, never by object identity. Do not normalize strings.

The proposed worker profile (64 MiB AS, 10s CPU, 20s wall, 64 FDs, core 0) needs separate operator review. Resource, recursion or library failure preventing prescribed checks is RESOURCE_HOLD, never semantic control success. Not every input below the byte cap is guaranteed to fit.

## Report schema and precedence

After decode_frame, read_report validates context (CONTEXT_INVALID), then:
1. Require an object root (SCHEMA_ROOT).
2. Check root keys, then root field types in order format_version, gcc_version, data_file, current_working_directory if present, files. Missing/unknown keys give SCHEMA_KEYS; wrong string/container/bool types give SCHEMA_TYPE.
3. Require format_version string "2" (FORMAT_VERSION).
4. Visit files in array order. At each object check exact keys, then recurse in the table order below. Numeric values require int, not bool (SCHEMA_COUNTER_TYPE), then range 0..9223372036854775807 (SCHEMA_COUNTER_RANGE). line_number starts at 1. Position zero is retained, not invented as a location. No unstated cross-counter or CFG invariant is inferred.
5. Bind in order GCC version, data_file, cwd presence/value, each file's allowed-name membership, then required-name presence: BINDING_GCC_VERSION, BINDING_DATA_FILE, BINDING_CWD, BINDING_FILE, BINDING_REQUIRED_FILE.

Root required: format_version, gcc_version, data_file, files; optional current_working_directory.
All table fields are required except explicitly optional:
- file: file string, functions array, lines array.
- function: name string, demangled_name string, start_line, start_column, end_line, end_column, blocks, blocks_executed, execution_count.
- line: line_number, count, unexecuted_block bool, block_ids integer array, branches array, calls array, conditions array; optional function_name string last.
- branch: count, source_block_id, destination_block_id, fallthrough bool, throw bool.
- call: source_block_id, destination_block_id, returned.
- condition: count, covered, not_covered_true integer array, not_covered_false integer array.
Other keys refuse. Non-root object-kind errors give SCHEMA_TYPE. Empty conditions arrays establish no condition instrumentation or MC/DC. Compile cwd is not gcov-output cwd. Bind data_file to the actual producer's declared positional-input identity.

Unsupported fields/versions retain raw bytes and HOLD. Emitted metrics, whole-source/header denominators, nonemitted-body gaps and tool/source/run binding remain distinct.

## Frozen cases and qualification boundary

The companion cases.json freezes literals, recipes and expected refusals. Frame-array positives qualify only decode_frame, not report ACCEPT. D/N cases through read_report must hit decoder bounds before SCHEMA_ROOT. An ACCEPT flag alone is insufficient: an outside judge compares the complete literal tree and exact decimal values.

The 20 integer selectors and seven variants define 140 future cases, not a universal proof. Each result/source control requires its OWN exact variant identity and healthy full positive: header-drop uses H with H_context; rounding uses L; collapse and decoder-bypass use B. An original-reader positive cannot substitute. Header-drop is post-admission result omission; rounding uses int(float(n)) on integers excluding bool; collapse is within each file. Targets retain frozen input and require the precise outside mismatch, not an early schema error. No monkeypatching. Generic nonzero, crash, timeout, RESOURCE_HOLD or unrelated refusal is invalid.

The four control families require four own-variant healthy calls and five target calls, separate from 223 input cases. Real-producer operations are additional. Commit this contract/cases first. Before implementation, materialize and freeze fixture bytes/digests under reviewed bounds. Hashes record custody, not expected results or execution. Recipe failure is setup HOLD.

Real adoption requires a separate pinned compiler/gcov source/header fixture and independent complete-counter/cardinality checks. GCC 14.2 upstream's one-JSON-per-input contract does not prove downstream binary correspondence. No 95-percent claim follows.

All 223 input cases, four result/source control families, reader and real-producer executions are UNRUN. Existing compiled R/G/P, full-runtime/resource/tool/startup/DSO/scratch and Warrant/real-export/provider/applicable language-runner prerequisites remain separate. Fuzzing is deferred.
