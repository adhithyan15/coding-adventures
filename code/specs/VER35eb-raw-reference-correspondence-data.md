# VER35eb — Bounded raw reference correspondence is data

Work item #22009 under #22005/#22007/#22008/#21303/#21161/#21158. Existing
PR babysitting and main-publication priorities come first. Commit this fixed
contract before code; prepare a reviewed local shelf while CI runs.

## Original bytes and established lookup interoperability

Add `ver35_coverage_references.correlate_coverage_references(payload)`, accepting
original immutable ELF bytes only. Re-admit unchanged raw filename and profile-
name decoders, including every earlier profile, wire, population and byte cap.
No DTO, path, parser, backend, hash implementation, version or limit override.
Keep both immutable decoded views and their original envelopes/bytes.

Pinned public LLVM0a5579eb649d3634a9c30ac873300cc2944fa070
CoverageMappingReader.cpp707–736/769–816 maps FilenamesRef to the hash of the
complete ENCODED filename region, including prefixes and compression bytes.
CoverageMapping.h1268–1272 and InstrProf.h647–665/1184–1239 map NameRef to the
exact nonempty profile-name bytes. Support/MD5.h47–51/110–119 defines the
existing low64 little-endian representation. Use the established standard
library solely for this fixed legacy-format interoperability; no custom
algorithm, attack, collision generation or hardness analysis. A lookup key is
not an authenticated identity, signature or source binding. If the established
implementation is unavailable, refuse with fixed text without a fallback.

## Shared exact-byte groups without semantic deduplication

Build separate filename and profile-name indexes. Each key retains one exact
byte value plus every original occurrence: module indices for encoded filename
tables, and (block index,name index) pairs for raw profile names. Identical
duplicates share a group and retain ALL ordered occurrences. Refuse a key
associated with distinct byte values rather than selecting the first/last.
Test that owned index primitive using literal keys and byte values; it is
container validation, not a claim to have generated a real hash collision.

Every raw function envelope must find both groups, otherwise refuse with fixed
text without names, paths, keys, digests or caller values. Preserve every raw
function index in order, including duplicate NameRefs, zero/max opaque hashes
and empty mapping bodies admitted by the earlier envelope profile. A function
link stores only group indices. The raw envelopes retain opaque FunctionHash,
headers and bodies; do not deduplicate functions, choose/replace dummy records,
decode mappings or infer semantic correspondence from population equality.
The native reader's dummy replacement at CoverageMappingReader.cpp623–664 is
a later mapping-semantics obligation.

Existing caps imply at most64 filename occurrences,4096 name occurrences and
4096 function links. Build occurrence groups once and reference them by index;
never expand records times candidate occurrences. Runtime work/storage and
fresh descriptions must grow linearly in admitted byte sizes and populations.
Do not rescan all names or modules per function. Reusing the same original
immutable ELF object in the two closed decoders is byte correspondence, not an
authenticated execution receipt.

Return frozen views/groups/function links with immutable tuples. Descriptions
give original/derived byte identities, fixed-width16-hex lookup/opaque hashes,
group occurrence indices and function-to-group indices without plaintext names.
Never repeat candidate lists per function or expose a file capability.

## Controls, checks and remaining obligations

Use independent literal known-answer format vectors and independently framed
ELF/module/name/function bytes. Test original-byte refusal, closed options,
binary and duplicate names, shared filename groups, missing name/file keys,
unchanged opaque fields/bodies and private/fresh/frozen descriptions. Identical
filename labels in literal/zlib mode must use their distinct encoded identities;
hashing decoded filenames instead must not correlate. Test owned index conflict
refusal directly without injecting/replacing the production hash function.

Exercise actual maximum distinct groups and actual maximum shared fan-in:
64 module occurrences,4096 name occurrences and4096 raw records, retaining
groups once and links by index. These controls must stay inside all unchanged
raw/decoded caps and check output cardinality/size without global limit or
imported-state mutation (CI-S16). Keep unavailable-provider error coverage
distinct from normally exercised fixed-format lookup behavior; do not add a
backend knob merely to force that host-dependent path.

Run meaningful focused coverage, full related tests, registry contract/runner
tests and the new registered command, Ruff, full docs/lessons/diff and exact-
head independent security review before verified local shelving. Actual data
inspection remains private and bounded, with no native parser/program. Return
the borrowed warehouse after shelving. Actual prerequisite main merges plus
fresh integration/checks/review precede a main-based PR.

This is exact-byte legacy-key correspondence only. Virtual file IDs, counter/
expression/region semantics, native dummy/semantic function selection, exact
source spans, complete mapping/function/instruction universes, source/native/
SDK/tool/evidence binding, authenticated origin, complete effects, capability
verdict and eligibility remain unestablished or unevaluated. No executor/store/
provider adoption, registry/key/account/enrollment/F13 or qualification.

## Fresh-main delivery contract

Deliver #22009 on actual main b7317ec9af7c9ad43408e213dd3ae0b089a2518b
after actual raw filename #22067/profile #22073/envelope #22066 merges.
Preserve the entire original normative prefix and all six original non-spec
blobs/modes exactly. Preflight every recursively resolved local production/test
import against both the approved shelf and current main. Commit this contract
before tests, then preserve tests/registry first and observe a missing-module
refusal before copying remaining implementation/docs.

Use only the established fixed legacy-format lookup interoperability above:
no custom algorithm, attack, collision generation, hardness work, hash override
or authentication claim. Literal-key container conflict controls do not model
or claim actual digest collisions. Actual labels/keys stay data, not authority.

Run focused meaningful coverage and all related pure data tests, registry
contracts and only this newly registered command, scoped policy, Ruff/docs/
lessons/whitespace and preservation proofs. Independent exact-head review
precedes a normal push/protected squash auto-merge; max2own main PRs. Observe
actual expected-head merge twice and both named native gates before final/
original archives, explicit fetch/reachability and clean owned checkout removal.
No actual native/private artifact/SDK/registry/key/account/signing/F13 operation.
No function-universe/effect/source/origin/eligibility qualification.

## Delivery observations

All ten transitive local production/test prerequisite blobs equal the approved
shelf and actual main. Specification then tests/registry committed first; the
missing-module refusal was observed before copying remaining files. All six
original non-spec blobs/modes and the normative prefix remain exact.

Fresh276pure tests across29modules pass with zero skips, excluding candidate/
artifact-entry/release-floor execution. Nine focused groups cover71/73
statements and16/16branches (98%combined); only the established-provider
unavailable exception is unexercised, without adding a backend or patch.
Seventeen registry contracts pass;41entries validate structurally and ONLY the
new reference command executed. Two scoped Python files have zero policy
findings and pass Ruff; docs/3008lessons/whitespace pass.

Known answers and fixed existing-library interoperability do not establish
authentication, hash strength or a semantic function universe. Literal integer
index-conflict controls are not generated digest collisions. All function/
mapping/source/effect/origin/eligibility qualifications stay unestablished.
No actual native/private artifact/SDK/registry/key/signing operation ran.
