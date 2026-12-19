# VER35dt — Foreign numeric JSON data preserves the strict diagnostic profile

#21390 under #21303/#21161/#21158 follows #21388 implementation while its
reviewed actual run continues. PR CI/conflict/merge/cleanup remains priority.
New files only: existing imported controller/native/JSON/compiler sources stay
unchanged during that live run. No exporter/backend/provider/lane adoption.

Pinned LLVM source0a5579eb649d3634a9c30ac873300cc2944fa070 exports JSON3.1.0
with floating summary percentages and signed-int64-clamped execution counters.
Existing ver35_json.decode_json must still refuse every float/nonfinite constant
with its original API, source bytes and diagnostics. Do not add an override,
parser hook, permissive flag or shared-profile widening. Saturated count
ambiguity belongs to a later coverage-schema receiver; this adapter admits
numeric JSON data only and does not close mapping completeness #21303.

Add ver35_llvm_json.decode_llvm_json(payload), accepting immutable bytes only,
with no caller knobs/services/backend. Fixed limits:512KiB original bytes,
depth18,100000 structural nodes/separators using the existing strict policy,
64ASCII characters per numeric token, explicit exponent magnitude at most512. Bounds
must precede numeric conversion and original-tree allocation. No global JSON,
integer-conversion, locale or Decimal context changes.

Use a bounded quote/backslash-aware byte pass outside strings. Recognize maximal
numeric tokens from the closed ASCII numeric alphabet; require complete JSON
number grammar and token/exponent lexical bounds without converting a number.
Preserve integer tokens exactly. Replace only admitted fractional/exponent
tokens with0 in a temporary structural-validation view no larger than the raw
input. Never rewrite quoted numeric lookalikes or structural separators, repair
malformed numbers, or use the temporary view as original identity or grammar.

Pass that view through unchanged strict.decode_json with fixed byte/depth/node
limits and its original duplicate/integer/constant checks. Discard its tree.
Then decode the ORIGINAL UTF8 bytes with standard JSON grammar, fixed existing
duplicate-field/integer/nonfinite handlers and a bounded exact Decimal parser
for fractional/exponent tokens. Recheck numeric token admission at conversion. Effective decimal scale is also
bounded by the token precision and explicit exponent limits.
No callback is caller-controlled. Integer literals remain true ints, decimal/
exponent literals become exact immutable Decimal values, strings/bools/null
retain their types. Original raw grammar is parsed too; a valid normalized view
alone never admits a malformed original. Decimal precision/exponent storage
must be independent of ambient arithmetic precision/rounding/trap settings.

Return the parsed data tree, not coverage admission, normalized bytes, source
bindings or authority. Consumers independently admit their closed schema,
counter types/ranges, two-source roles, saturation and segment/line relationships
against original raw-byte identities. Keep branch/region/raw mapping universe,
source/effect/origin/capability/eligibility unresolved. No file/process/network/
environment/default native service, candidate execution, registry/key/account/
enrollment/F13 or package qualification operation is added.

All refusals use fixed LLVMJSONError text without input/key/path/number details.
Tests independently compare valid finite data with standard exact-Decimal JSON;
cover integers versus Decimal/string/bool/null, negative zero, exact precision,
hostile arithmetic context, quotes/escapes/Unicode numeric lookalikes, malformed/
truncated/duplicate/nonfinite forms, original grammar, all token/exponent/byte/
depth/node exact boundaries and +1, and huge numeric tokens before conversion.
Prove structural overflow refuses before Decimal allocation and old strict float
refusals/diagnostics remain unchanged. High meaningful focused coverage, full
VER35/registry/Ruff/fullDocs/lessons/diff checks, active-controller source hashes
unchanged and independent exact-head read-only review before push. Preserve the
ancestor actual-run push hold; no private evidence export.

## Standalone main delivery

This main-based slice delivers only the pure numeric JSON data adapter for
#21390. Its fixed strict JSON dependency is already on main. The five
implementation/test/documentation/registry/changelog files retain the reviewed
warehouse bytes. Native producers, measurement, segment reconstruction and
coverage-schema/source/origin/effect qualification remain separate. This
delivery does not change the strict decoder or execute tools/candidates.
