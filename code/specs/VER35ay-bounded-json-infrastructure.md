# VER35ay — Independent bounded JSON infrastructure

#21269 extracts the warehouse's already reviewed ver35_json data receiver as a
small independent prerequisite. No compiler inventory, host adapter, evidence
store, source-object reader, qualification workflow or policy authority belongs
in this PR. Its API and bytes stay compatible with later warehouse consumers.

## Pure bounded data boundary

decode_json(payload, *, max_bytes, max_depth, max_nodes) accepts exact immutable
bytes and type-exact positive integer limits. Absolute ceilings are16MiB,
depth32 and100000 structural units. Before JSON tree allocation, a string-aware
scanner bounds container depth and counts containers/separators outside strings.
This is a punctuation budget, not a claim to count every semantic tree node or
validate JSON syntax. Brackets and escapes inside strings do not affect depth.
The standard-library parser remains responsible for grammar/trailing data.

Reject absent/empty/mutable/wrong-type/oversized input, unsupported limits,
invalid UTF-8/grammar, duplicate object fields at every nesting level, floats,
exponents and nonfinite constants. Bound integer tokens to4300 characters before
conversion rather than changing Python's global limit. Python's own stricter
integer setting may refuse smaller values; failures remain fixed JSONError.
Exact integers including negatives, booleans and null remain data. Consumer
schemas must separately bound integers and reject booleans where integers are
required. The helper does not impose a53-bit policy or reject negative zero.

JSON string escape semantics, including escaped surrogate values, belong to
consumer schemas. Parsing UTF-8 bytes does not establish that every decoded
string can be re-encoded as UTF-8. The helper does not require canonical JSON,
normalize source, authenticate producer origin or approve any capability.

All malformed/unsupported results use bounded fixed JSONError text without
input values, duplicate key names or local paths. No filesystem, process,
network, environment, clock, random, standard streams or implicit backend is
acquired. It is a reusable pure computation function with explicit limits.

## Extraction and controls

Extract ver35_json.py and the existing standard-library-only JSON test module
without changing the shared API. Give this independent slice its own README,
CI registry shard and root changelog. Existing meaningful controls cover
whitespace, escapes, punctuation in strings, exact data values, nested duplicate
keys, malformed/UTF-8/float/exponent/nonfinite/trailing input, limit types and
ceilings, depth/structure/byte budgets, integer token conversion and no-host
computation. Add controls for any extracted boundary not already exercised.
Use meaningful coverage and Ruff; independent read-only exact-diff security
review must pass before push. Verify sparse-worktree index materialization and
the final bounded diff before opening the PR.

No store or compiler consumer is migrated in this extraction. Later PRs may
import this helper after their own bounded schema/context checks. A successful
JSON parse is not source correspondence, semantic completeness, an authenticated
receipt or eligibility. F13 remains unavailable; no registry, key, enrollment,
account, signing or publication action. Parent #21158.
