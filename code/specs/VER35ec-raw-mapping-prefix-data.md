# VER35ec — Virtual-file and symbolic expression prefixes are partial data

Work item #22010 under #22009/#21303/#21161/#21158. Keep existing PR
babysitting/publication priorities first. Commit this fixed contract before
implementation; prepare a reviewed local shelf while CI waits.

## Original byte profile and exact partial scope

Add `ver35_mapping_prefixes.decode_mapping_prefixes(payload)`, accepting only
original immutable ELF bytes. Re-admit unchanged VER35eb reference correspondence
and all earlier profiles, integer/wire/population bounds and exact-byte groups.
No DTO, path, parser, backend, version, source provider or limit option.

Pinned public LLVM0a5579eb649d3634a9c30ac873300cc2944fa070
CoverageMappingReader.cpp191–229/397–438, CoverageMapping.h106–115 and
CoverageMappingWriter.cpp123–150/187–199 define each raw mapping prefix:
virtual-file count, that many filename indices, expression count and two
encoded counter terms per expression. Decode exactly that prefix, preserving
the COMPLETE remaining region tail as opaque bytes. Accepting a prefix does
not validate or consume a complete mapping program. Empty/truncated bodies may
refuse this new profile without changing the earlier raw envelope receiver.

## Bounded two-phase planning without file authority or evaluation

Require canonical unsigned64 varints, at most10bytes, without redundant terminal
zero groups, overflow, truncation or missing termination. Require virtual-file
count0..256 and expression count0..4096 per record, and at most16384 of each
population across all raw records. Check minimum remaining bytes before loops:
one byte per virtual-file index and two per expression. Earlier64KiB per-body,
1MiB aggregate body and4096-record bounds remain unchanged.

Use the function link's shared filename group and a representative module's
identical encoded table. Version7 RETAINS the initial CWD at raw table index0:
Reader.cpp154–168/1375–1378/403–412 passes/selects the complete table without
rebasing. Preserve raw index I and select label[I]; require I<len(labels).
This narrow profile explicitly refuses I==0 (CWD), rather than shifting later
indices down. Thus table[CWD,first,last] maps raw1 to first and raw2 to last;
raw0 is unsupported and raw3 is out of range. Preserve duplicate/ordered virtual
entries; do not join paths, acquire a source, grant a handle or infer existence.
A table with only CWD supports zero virtual files but no admitted index.

Each expression has exactly two canonical unsigned32 counter words. Low two
bits:0 zero,1 direct counter reference,2 subtract-expression reference,3 add-
expression reference. Zero must use the writer's canonical word0; other
zero-tag words refuse in this narrow profile. Reference ID is word shifted
right by2; expression IDs must be below the declared expression count. Preserve
exact words, kinds, IDs and observed add/subtract reference tags. Direct-counter
IDs up to2^30-1 remain reported data without a live profile extent binding.
Preserve forward/self references without recursive traversal/evaluation. An
observed reference tag is not a final resolved expression-definition operator;
graph consistency, cycles, operator agreement and evaluation remain unchecked.

First scan all prefixes to validate extents/fields and aggregate populations,
retaining only bounded offsets/count plans. Materialize virtual-index/token
tuples only AFTER every prefix plan passes. Rescan immutable bodies linearly;
do not expand occurrence candidate lists per function or recursively resolve
expressions. Prefix views retain every original raw record and function index,
including repeated names/hashes, without semantic/dummy selection.

## Immutable partial identities and meaningful controls

Return frozen reference view plus ordered mapping-prefix records retaining the
original complete mapping bytes, exact prefix bytes, untouched region tail,
shared filename-group index, virtual-file indices and immutable paired counter
terms. Fresh descriptions identify original/prefix/tail scopes, counts, indices
and exact uint32 words/kinds/references/tags without plaintext labels. Errors
have fixed text without paths, labels, hashes, input values or sizes.

Independent byte fixtures cover zero/multiple tables, literal raw1/raw2/CWD0/
out-of-range3 controls and last valid/first-invalid full-table indices, private
labels, canonical/truncated/
overflow integers, true uint32 counter maximum/+1, canonical zero, add/subtract,
forward/self and out-of-range expression references. Exercise real per-record/
aggregate and combined maxima with4096 raw records inside unchanged earlier
caps. Verify original/prefix/tail identity, opaque tail preservation, no graph/
region/effect evaluation claim, closed APIs, privacy and immutability. No global
limit changes, imported-state replacement or callback test hooks (CI-S16).

Run meaningful focused coverage, full related tests, registry contract/runner
tests and the new registered command, Ruff, full docs/lessons/diff and exact-
head independent review before verified local shelving. Actual retained data
inspection stays private and bounded without native execution. Return the
borrowed warehouse after shelving; actual prerequisite main merges and fresh
integration/checks/review precede a main PR.

Region parsing, expression-graph consistency/evaluation, counter/profile extent,
expansion/dummy/semantic function selection, exact source spans, complete
mapping/function/instruction universes, source/native/SDK/tool/evidence binding,
authenticated origin, complete effects, capability verdict and eligibility
remain unestablished or unevaluated. No executor/store/provider adoption,
registry/key/account/enrollment/F13 or package qualification.


## Fresh-main delivery contract

Deliver #22010 on actual main1aee91cef369c3d724b37402995b3ac5fcacbc0f
following the actual expected-head #22077 raw-reference merge and both native
required gates. Preserve the complete normative prefix above and all six
approved non-spec blobs/modes from996cb09a8497d5515070d743002f7bb0e11933fc.
The entire recursively resolved local production/test AST import closure has
12 prerequisite modules whose blobs/modes are exact original and current main.

Commit this delivery contract before tests/registry. Observe the missing
mapping-prefix module before copying the remaining implementation/docs, then
run focused meaningful coverage, all related pure data tests, existing registry
contracts and only the new registered command, scoped policy, Ruff, docs/lessons
and whitespace. Preserve the actual unsigned integer/raw filename-index and
opaque-tail controls and all original bounds. No native parser, program, Rust
SDK/candidate or private actual evidence execution. Standard fixed legacy lookup
interoperability is inherited unchanged; no new cryptographic algorithm or
origin/authority claim.

Independent exact-head security review precedes a normal push, attached PR and
protected squash auto-merge. Maximum two own main PRs. Confirm actual expected-
head merge twice plus both required native gates; preserve final/original refs
with explicit fetch/reachability before clean owned delivery-worktree removal.
This remains partial prefix DATA, with region/graph/source/effects/universes/
origin/eligibility obligations unchanged. No registry, key, signing, account,
enrollment, F13, provider adoption or qualification operation.

## Fresh-main observations

The actual missing ver35_mapping_prefixes module was observed after the spec
and original tests/registry commits and before implementation copying. All six
non-spec blobs/modes and the complete original normative prefix remain exact
996cb09a8497d5515070d743002f7bb0e11933fc. All12 recursively resolved local
production/test import prerequisites remain exact original/current main.

Fresh12 focused groups pass, with112/112 statements and42/42 branch edges
covered. Full288 pure tests across30 modules pass with zero skips. Existing
17 registry contracts pass; all42 entries are structurally valid, and only
the new mapping-prefix registered command was executed. Two scoped Python
files have zero policy findings; Ruff, docs/3010 lessons and whitespace pass.
No native/SDK/candidate or private actual evidence execution was performed.
Partial prefixes and opaque region tails remain data, with no promotion of
region/graph/effect/source/origin/eligibility obligations.
