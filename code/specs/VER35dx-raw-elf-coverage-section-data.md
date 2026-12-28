# VER35dx — Independent bounded ELF coverage-section data inventory

#21405 under #21303/#21161/#21158 follows reviewed original-scope JSON export
#21400. P0 Books repair #21402/#21403, active exact-head PR checks and genuine
failure/conflict/cleanup work remain first priority. This dedicated delivery
follows actual passive ELF#22015 merge4c4b9f7b42089138923b009dd4a125a5ff46a8a4;
its production and fixture-helper blobs match the reviewed prerequisite exactly.
Commit this current-main contract before tests/code. No new native execution
or host native parser.

## Profile and original-byte bounds

Add `ver35_elf_coverage_sections.decode_coverage_sections(payload)` accepting
immutable bytes only, with fixed ELF64/little-endian/x86_64 context and no caller
path/parser/backend/architecture/limit override. Check64..8MiB original bytes
before calling unchanged `ver35_elf.project_elf64(..., architecture="x86_64")`.
Preserve all old loader projection behavior, APIs and tests. Native loader
projection does not consult section tables; this new separate data profile does.

Read the original ELF header's section offset, stride, count and name-table
index. Require stride64, count2..256, name-table index1..count-1 and section
offset>=64 aligned to8. Reject zero/extended counts and SHN_XINDEX encodings;
section0's entire64-byte null header must be zero. Bound the complete table
inside the original file and refuse overlap with ELF/program headers before
constructing section records. No alternate-endian,32-bit,relocatable/object or
foreign architecture profile is introduced.

Decode each original64-byte section header with all fields retained: index,
name_offset, type, flags, address, offset, size, link, info, alignment and entry
size. Non-null section kinds cannot be0. Link is a valid section index or0;
info remains opaque because its meaning depends on type. Alignment is0,1 or a
power of2; address+size cannot exceed2**64. Never allocate from address,
alignment, info or entry size. Section flags/types outside selected payloads
are retained opaque metadata, not instruction or memory-permission admission.

Every nonempty file-backed extent must fit the original file, avoid ELF/program/
section-header bytes and avoid every other nonempty file-backed section extent.
Zero-size extents remain explicit. SHT_NOBITS has no file payload: require its
offset<=file length and virtual size<=512MiB, retain its logical size distinctly
and do not slice/infer file bytes from it. These are narrow data-profile bounds,
not full ELF semantics or virtual-address mapping validation.

## Names and selected raw payloads

The indexed name table must be SHT_STRTAB with flags/address/link/info/entry-size0,
alignment1,1..64KiB and leading/trailing NUL. Each non-null section name resolves
at its original table byte offset, terminates within128ASCII characters and
matches `[A-Za-z0-9_.$+-]+`. Require nonempty unique names without sorting or
deduplication. ELF suffix-sharing is permitted: a name offset need not follow a
NUL. Retain original name offsets/table bytes through the original file identity;
never rewrite the string table or canonicalize names.

Pinned public `InstrProfData.inc` at rust-lang/llvm-project revision
0a5579eb649d3634a9c30ac873300cc2944fa070 declares five coverage-family names:
`__llvm_covmap`, `__llvm_covfun`, `__llvm_covdata`, `__llvm_covnames`,
`__llvm_covinit`; also retain `__llvm_prf_names` as a selected raw names role.
Do not assume only classic covmap/covfun/profile-names layout or infer raw
coverage version from JSON3.1.0. Unknown names starting `__llvm_cov` or `.llvm_cov`
refuse rather than silently disappearing. Other unselected section headers,
including profiling auxiliaries, stay in the complete declared inventory.

Each selected role requires SHT_PROGBITS, no SHF_COMPRESSED or executable-section
flag, and entry-size0. Retain all other flags/link/info/address metadata without
giving them an execution/source/mapping meaning. Bound aggregate selected raw
payloads to2MiB before slicing any selected payload. Preserve section order,
indices, original offsets and exact immutable bytes/length/SHA256. Empty selected
payloads and absent roles remain distinct; no coverage role is mandatory at
this inventory-only stage. Do not decompress filenames or decode mapping records.

## Result, controls and remaining gaps

Return a frozen original-file/loader projection, complete tuple of declared
section headers and tuple of selected raw-section records. A JSON-ready
description retains full-file identity, table/name-table locations, every
header, selected identities and explicit absent known roles. State data-only,
section-table-declared scope, unadmitted raw mapping version/records, unknown
mapping/source/effect/authenticated-origin/capability/eligibility. Neither an
empty inventory nor a known section name proves a code/instrumentation property.

Use independent complete synthetic ELF/header/table/string/payload fixtures;
no fixture is executed. Test old loader refusal before section decoding,
closed API/immutable models/no host service, all header/stride/index/null/name/
suffix/duplicate/namespace/type/encoding/link/alignment/range/overlap/NOBITS
guards, empty-versus-absent roles and retained identities. Real8MiB file,
256section,64KiB name-table,128-character name and2MiB selected aggregate
boundaries and+1 must reach the intended guard without lowering constants or
being hidden behind an unrelated invalid fixture. Bound diagnostics use fixed
text without source/section/payload/path values.

High meaningful focused coverage, full VER35/registry/Ruff/full documentation
shards/lessons/diff checks and independent exact-head review precede push. If
retained original producer artifacts are admitted afterward, do so only as
bounded data through this pure reader, keep detailed identities/inventory
private and make no new native-execution or reproducibility claim.

Resume compatibility clarification (#21985): current main's CI-S16 forbids
runtime replacement of imported functions and host APIs. Use direct complete
byte fixtures and fixed diagnostic assertions, including independently invalid
later premises for ordering controls. Review allocation ordering directly;
do not add parser/backend or limit knobs for test instrumentation. A closed
byte API and source review do not demonstrate denial of ambient host services
at runtime. Confinement and independent observation remain separate obligations.

This inventories what the ELF section table declares; it cannot establish
complete file/instruction/function mapping, compiler/source honesty, runtime
registration, raw coverage-record semantics or absence of hidden data. Later
separately versioned readers must independently decode raw mapping versions,
filenames/functions/regions and reconcile them with owned exports. Keep #21303
open. No loader/candidate execution, host readelf/LLVM parser, executor/store/
provider adoption, registry/key/account/enrollment/F13 or release qualification.

## Standalone main delivery

This dedicated main delivery for #21405 adds only the bounded section-table
inventory. Preserve all five implementation/test/README/registry/root feature
blobs exactly as reviewed, including CI-S16-compatible direct controls.
Dependency#21993 actually merged through PR#22015 at
4c4b9f7b42089138923b009dd4a125a5ff46a8a4. Preflight both loader production
and test fixture helper against the approved shelf before copying; merged
#21344 is a distinct loader-request journal, not that byte-reader dependency.

The earlier missing-import test attempt remains failed historical validation;
local prerequisite composition did not retrospectively pass it or establish
main availability. This actual main delivery now reruns its complete related
pure-data closure and exact-head review. Retained actual producer artifacts are
outside this delivery; no private/native inspection, parser or code runs here.

Keep raw version/record decoding, independent mapping completeness, source/
effect/origin and qualification open. Scheduling remains under #21158. Archive
and remove only this clean owned dedicated checkout after actual merge and both
required native GitHub Actions gates. Preserve borrowed/shared/user checkouts;
this dedicated PR does not authorize their removal. No new executor/store/
provider/native/signing/registry authority. Do not rewrite reviewed code, add
parser/limit overrides or change policy allowances to make tests pass.
