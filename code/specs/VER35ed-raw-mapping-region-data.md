# VER35ed — Complete supported region framing remains data

Work item #22011 under #22010/#21303/#21161/#21158. Existing exact-head PR
babysitting and dependency-ordered publication come first. Commit this fixed
contract before code; prepare a reviewed local shelf while CI waits.

## Original-byte admission and the two file-index spaces

Add `ver35_mapping_regions.decode_mapping_regions(payload)`, accepting only
original immutable ELF bytes. Re-admit unchanged CORRECTED VER35ec mapping
prefixes and every earlier profile/bound/group identity. No DTO, path, parser,
backend, version, source provider or limit option. Preserve every raw function
record and all original prefix/tail bytes without semantic/dummy selection.

Pinned LLVM0a5579eb649d3634a9c30ac873300cc2944fa070
CoverageMappingReader.cpp238–395/432–438, CoverageMappingWriter.cpp202–297 and
CoverageMapping.h233–261 define region arrays. There is exactly one counted
subarray per virtual-file position, including a zero-count subarray. Virtual
IDs are zero-based positions in the prefix map; their mapped filename-table
indices remain ORIGINAL unshifted indices with CWD0 explicitly refused.
Table[CWD,first,last] and map[1,2] therefore bind virtual0→raw1→first and
virtual1→raw2→last. Expansion targets are virtual IDs, not raw filename indices.
Keep both index fields explicit; never acquire/join/normalize/lookup a file.

## Bounded complete arrays and exact field profile

Use canonical unsigned64 varints and unchanged prefix reader rules. At most
4096 regions per subarray AND raw function, and16384 across all functions.
Before loops, apply these count ledgers and at least five remaining bytes per
region (combined word plus four coordinates). All additional fields must have
complete extents; all function-tail bytes must be consumed exactly. No ignored
zeros/padding inside DataSize, unknown-kind skipping or partial accepted tail.
All earlier64KiB/1MiB body, prefix-population and4096-record caps remain.

The combined region word is unsigned32. If its low two bits are nonzero, it
is a code counter term using the unchanged prefix uint32/expression-ID rules.
Otherwise, bit2 selects expansion and bits3+ are an in-range expanded virtual
ID. With bit2 clear, bits3+ select known kind0 code,2 skipped,4 branch,5 MCDC
decision or6 MCDC branch; other values refuse. Code0 has an explicit zero term;
skipped/expansion/decision have no separately serialized counter term. Branch
and MCDC branch read two bounded counter terms. Retain symbolic words/kinds/IDs/
reference-operator tags without evaluating or resolving any graph.

MCDC branch reads raw condition/true/false plus-one IDs, each at most32767 and
condition ID nonzero. Retain raw triplets and separately derived minus-one
values (successor0 becomes-1). Decision reads unsigned32 bitmap index and
condition count0..32767, retained directly. These are encoded field checks,
not graph, bitmap, counter or profile binding.

Each region then reads unsigned32 line-start delta, column-start, line length
and encoded column-end. Reset accumulated line-start to0 in each virtual-file
subarray; refuse accumulation/end-line overflow instead of wrapping. Column-
end bit31 marks gap and is stripped for the derived range. This narrow writer-
compatible profile allows that flag only on code-counter regions; refuse
other kind/gap combinations rather than overriding their meaning. After gap
extraction, column0/0 becomes the native whole-line sentinel1/UINT32_MAX.
Retain both encoded four words and derived(startLine,startColumn,endLine,
endColumn), whole-line/gap flags, and refuse reversed lexicographic ranges.
Reported line0/large columns are still unbound data, not actual source spans.

## Two-phase immutable views and scoped controls

First scan/validate ALL arrays/fields/function+aggregate ledgers without
materialized region records or copied region slices. Then rescan the same
immutable tails linearly to build frozen records. No recursive expression,
expansion or MCDC graph traversal, fixed-point counter propagation, semantic
function selection or candidate-occurrence expansion. Shared groups remain
shared; work/storage/descriptions grow with bounded bytes and populations.

Return frozen prefix view plus per-function region batches with exact tail
bytes, ordered subarray counts and immutable regions. Regions retain mapping-
relative offsets/exact encoded slices, both file index spaces, combined word,
serialized/effective kinds, symbolic counter terms, expansion target, raw/
derived MCDC parameters and encoded/derived coordinates. Fresh descriptions
give byte identities/indices/fields without plaintext reported labels. Fixed
errors disclose no paths, names, hashes, caller values or counts.

Independent fixtures pin literal kind/index words, every known region kind
and extra field, zero/multiple arrays/regions and line-base resets, exact
consumption, malformed/canonical/overflow integers, counter/expression and
expansion/MCDC/u32 coordinate boundaries, sentinel/gap and unsupported combos,
range/overflow refusals, actual per-function/aggregate regions and+1, plus
combined4096-record/prefix/region maxima inside unchanged bounds. Test original/
prefix/tail/region identity, raw duplicates, immutable private descriptions
and closed APIs. Use direct CI-S16 controls without imported-state/limit hooks.

Run meaningful coverage, full related tests, registry contract/runner tests
and the new registered command, Ruff, full docs/lessons/diff and exact-head
independent security review before verified shelving. Retained inspection is
private/bounded data only; no native parser/program. Return the borrowed
warehouse after shelving. Actual prerequisite main merges and refreshed
integration/checks/review precede a main-based PR.

Complete supported byte framing is not semantic coverage or authentication.
Expression/operator graph consistency/evaluation, live counter/profile extents/
values, expansion propagation, MCDC graph/bitmap binding, dummy/semantic
function selection, actual source byte/character spans, independently complete
code universes, source/native/SDK/tool/evidence binding, origin, complete effects,
capability verdict and eligibility remain unestablished or unevaluated. No
executor/store/provider adoption, registry/key/account/enrollment/F13 or
package qualification operation.


## Fresh-main delivery contract

Deliver #22011 on actual prefix main9ed67e2dfea20c89d83fa586b2a1a8a1526f0839
after #22079's actual expected-head merge and both required native gates.
Preserve all five original non-spec blobs/modes and the complete normative
prefix above fromc7f187f44fe5d5134884d616c48689f8df36141c. The whole recursive
local production/test AST import closure has14 prerequisite modules whose
blobs/modes are exact original/current main.

Commit this delivery contract before original tests/registry. Observe the
missing mapping-region module before copying remaining implementation/docs.
Run focused meaningful coverage, all related pure data tests, existing registry
contracts and only the new registered command, scoped policy, Ruff, docs/lessons
and whitespace. Preserve the independent literal virtual/raw-index and field/
budget controls. Complete supported framing remains DATA, with all semantic/
source/effect/origin/universe/eligibility obligations above unchanged.

Independent exact-head review precedes normal push, attached PR and protected
squash auto-merge; max two own main PRs. Confirm actual expected-head merge
twice plus both required gates; archive final/original refs with explicit
fetch/reachability before removing only the clean owned delivery worktree.
No native parser/program, SDK/pilot/LLVM/container/private actual evidence,
registry/key/signing/account/enrollment/F13 or qualification operation.

## Fresh-main observations

The original missing ver35_mapping_regions module was observed after the
spec and original tests/registry commits, before implementation copying. All
five non-spec blobs/modes and the entire normative prefix remain exact
c7f187f44fe5d5134884d616c48689f8df36141c. All14 recursively resolved local
production/test import prerequisites remain exact original/current main.

Fresh13 focused groups pass, with144/144 statements and50/50 branch edges
covered. Full301 pure tests across31 modules pass with zero skips. Existing
17 registry contracts pass; all43 entries are structurally valid, and only
the new region command executed. Two scoped Python files have zero policy
findings; Ruff, docs/3011 lessons and whitespace pass. No native/pilot/SDK/
LLVM/container/private actual evidence execution was performed. Byte-framing
completeness is separate from graph, source, effect, origin, universe and
eligibility obligations, all retained without promotion.
