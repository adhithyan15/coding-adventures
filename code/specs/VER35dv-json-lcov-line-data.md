# VER35dv — Closed two-source JSON/LCOV line-data correspondence

#21401 is the pure-data prerequisite of isolated owner-bound export #21400,
under #21303/#21161/#21158. This standalone local composition uses reviewed
source/summary/line/two-source LCOV and segment prerequisites. Their actual
main publication remains separate; #21394/#21399 have merged.
Fresh main fetch/integration and backlog reprioritization precede this item.
Commit this specification before implementation; no native run or command edit.

## Closed API and ownership limits

Add `ver35_json_lcov_lines.decode_json_lcov_lines(json_payload, lcov_payload,
*, manifest, source_members, expected_sha256)`. All arguments are original
immutable bytes or the existing closed source-member mapping. No new parser,
service, backend, caller limit, path, command or native parser is acquired.
Reuse unchanged source-bundle, two-source LCOV, numeric JSON and segment-array
decoders. JSON and LCOV are each at most512KiB (at most1MiB combined); source
manifest/member policies remain unchanged. Source admission through the existing
LCOV receiver precedes JSON parsing. Preserve its complete original LCOV report,
normalized summary and retained source bundle. Every error uses fixed text.

This is a separately named **file-line JSON data profile**. It expects a future
fixed native `--skip-functions` command; it does not discard function records
from a document. Admit exactly root keys `data,type,version`, exact true-string
type `llvm.coverage.json.export` and version `3.1.0`, and one data object with
exact keys `files,totals`. Functions, extra sections/keys, alternate versions,
summary-only documents and unsupported flags refuse.

`files` contains exactly two objects, in retained bundle order, with exact
filenames `/input/producer-src/main.rs` and `/input/producer-src/statements.rs`.
Each object has exactly `filename,branches,expansions,mcdc_records,segments,summary`.
Branches, expansions and MCDC records must be empty true lists in this initial
profile. Refuse foreign filenames, duplicates, reversed roles, any nonempty
unsupported array or an omitted/extra field rather than silently ignoring it.
No complete function/expansion/branch/MCDC universe is inferred from this profile.

## Metrics, segments and finite agreement

Each file summary and totals has exactly the six pinned public categories:
`lines,functions,instantiations,regions,branches,mcdc`. The first three contain
exactly `count,covered,percent`; the last three also contain `notcovered`.
Counts are true ints in0..2**32-1, covered<=count and notcovered=count-covered.
Percent is a true int or exact Decimal, finite and in0..100. Require0 when
covered=0,100 when covered=count>0, and strictly between those endpoints when
0<covered<count. Interior values remain retained reported data; do not claim
exact floating rounding equality with a recomputed ratio. Never coerce numeric
types or alter the ambient Decimal context. Branch/MCDC counts must be0 for
this initial line-only profile. Regions/instantiations remain separate metrics.
Totals' count/covered/notcovered equal per-file sums in each category; totals'
reported percent has the same endpoint/range guards, not a weighted-rounding
equivalence claim. Bound every operand before arithmetic.

File functions count/covered must equal its original LCOV FNF/FNH; file lines
count/covered must equal original LCOV LF/LH. These are function-group metrics,
not unique mapped-line totals. Branch counters agree through their fixed0
profile. Preserve unequal function-group sums and unique row counts.

Each segments member is a true list, with aggregate at most8192 across the two
files. Before serializing a derived data view, require every segment to be a
six-field true list with true int first3 fields and true bool final3 fields.
This prevents Decimal/string/bool coercion and unsupported serializer callbacks.
Compact ASCII serialization of these bounded integer/bool arrays supplies only
a derived view to unchanged `decode_segment_lines`; its identity is explicitly
**derived-segment-array**, never the original document identity or origin.
Keep original JSON bytes separately. Existing strict coordinate order, count
strictly below INT64_MAX,8192-segment and4096-scan-span limits remain unchanged.
Every admitted segment line must fit its retained source's physical-line count.
Columns retain the structural coordinate bound; no source-column/span or macro
mapping authenticity is established. Reconstructed complete ordered rows must
equal that same source role's original LCOV rows, without sorting or dropping.
The original two-source LCOV profile still requires nonempty rows for each role;
an empty/unmapped JSON array cannot bypass that requirement.

## Retained result and checks

Return frozen original JSON/LCOV/source data, frozen per-file summary metrics,
frozen totals and immutable derived segment/row data. Retain all admitted fields
and original document bytes; no unsupported field is discarded. Description
clearly distinguishes raw JSON identity from derived array identities and
reports only common-producer **data correspondence**. Native/source/ELF/profile/
tool owner binding, complete mapping/source/effects, capability honesty,
authenticated origin, production/SDK coverage and eligibility remain unknown.
Omitted function records and empty-only unsupported arrays remain explicit.

Use a complete literal two-source positive fixture where function-group line
sums differ from unique rows and original raw JSON formatting differs from its
derived arrays. Independently check exact immutable retention/identities and
fixed diagnostic scope. Exercise header/version/unknown/root/section/file role/
unsupported-array/category/metric/type/percentage/saturation/physical-line/
LCOV summary/row/total drift and complete independent source-bundle negatives.
Real512KiB JSON boundary and+1, combined admission limits, aggregate8192 segments
and+1 and existing per-file source/LCOV/segment limits must be meaningful.
Negative controls retain an independently valid premise before the intended
cross-document disagreement. Preserve original full-uint64 LCOV and strict JSON.
High meaningful focused coverage/full VER35/registry/Ruff/full documentation
shards/lessons/diff checks and independent exact-head review precede push.

Pinned public source is rust-lang/llvm-project revision
0a5579eb649d3634a9c30ac873300cc2944fa070: CoverageExporterJson.cpp renders exact
fields and summary categories, CodeCoverage.cpp declares skip-functions, and
CoverageMapping.cpp supplies the previously reviewed segment semantics. No
actual native producer claim is made until separately specified #21400 work.
JSON and LCOV share CoverageMapping; their agreement cannot establish raw
mapping-universe completeness. Keep #21303 open. No executor/store/provider
adoption, candidate execution, registry/key/account/enrollment/F13 operation.

## Standalone dependency and CI-S16 controls

For #21401, preflight the entire production/test fixture import graph before
copying code. This shelf composes reviewed source-bundle #21986, segment #21990,
summary #22003, line #22004 and two-source LCOV #21357 work. Validate that local
composition without claiming all prerequisites are already on main. Preserve
production/registry bytes and every fixed schema, bound, refusal and unknown.

Replace remaining imported-function spies with direct fixed-error controls
for CI-S16/#21985: type/source refusals; aggregate overflow with a later invalid
segment field; JSON byte refusal despite invalid LCOV; and LCOV/source refusal
despite malformed JSON. Review validation/allocation ordering directly instead
of adding parser/backend hooks. Preserve real fully valid JSON-byte, segment,
scan-span and counter positives/+1. No runtime ambient-service denial is proved.

This profile bounds segment line numbers against retained physical source
lines; segment columns retain the fixed coordinate bound of the existing
algorithm. It does not certify character/byte source spans or source semantics.
Original-document and derived-segment identities remain separate, and two
formats sharing CoverageMapping cannot establish an independent universe.
After actual prerequisite merges, refresh main, rerun affected checks and
obtain exact-head review before publishing the PR. Preserve/return the borrowed
warehouse checkout; current PR babysitting and #21993 priority remain first.
No native execution, registry/key/account/enrollment/F13 or qualification.


## Main delivery after actual two-source LCOV merge

This delivery starts at actual main7669072073d192a960b7f26b2fa8ecd6be8de79a
where #22056 merged at its expected661b879d99b01ffdfea8042171a7fc6aa2aa57a3
head with both native required gates successful. Its source/summary/line/segment
prerequisites are now actual main code. Before this spec, the complete original
production/test-fixture AST import closure was resolved and every prerequisite
blob matched original reviewedf4c53db5af2633c676c05785d84c82ed051ea70d.
The copied delivery does not make that original shelf an ancestor; retain and
archive both histories after actual merge.

Preserve all six non-spec paths byte-for-byte from that reviewed shelf: pure
production decoder, thirteen-group tests, portfolio entry, data-scope guide,
changelog and existing patch-workflow lesson. Preserve this entire normative
spec prefix. Add only this delivery appendix; do not alter limits, algorithms,
errors, test premises, schemas, registry behavior, producer commands or native
evidence. Commit spec before test/registry and implementation copies.

Run a fresh bounded related pure-data suite including all thirteen focus groups,
meaningful100%focused statement/branch coverage, registry/runner contract checks
and structural validation of all entries while executing ONLY this new command.
Exclude native candidate/artifact/release-floor execution. Check scoped policy,
Ruff/docs/lessons/whitespace, exact blobs/modes and unchanged import prerequisites.
Independent exact-final-head review precedes normal push, PR attachment and
protected squash auto-merge. Verify actual merge twice at expected head with
both named native CI gates, archive/fetch both histories and remove only the
clean OWNED delivery checkout. Common CoverageMapping agreement is data only;
independent mapping completeness #21303, source/effect/origin/runtime/CI evidence,
SDK qualification, native/browser confinement and F13 remain unresolved.
No candidate/nativeSDK/LLVM/container/private actual evidence/registry/signing/
key/account/enrollment or package qualification operation.

Fresh delivery observations:233related tests across25pure-data modules pass
with zero skips, excluding candidate/artifact-entry/release-floor execution.
All13focus groups pass with113/113statements and46/46branches covered.27registry/
metadata contract tests pass;37entries are structurally valid and only this
new thirteen-test registered command was executed. Two scoped Python files
have zero policy findings, Ruff passes, and docs/2996lessons/whitespace pass.
All six non-spec blobs and canonical Git modes exactly match the original
reviewed shelf; all nine transitive production/test-fixture prerequisites stay
byte-exact. Origin/main still resolves to the stated766907baseline. These are
bounded development checks, not authenticated release or native evidence.
