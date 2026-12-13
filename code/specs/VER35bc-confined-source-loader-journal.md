# VER35bc — Independent preloaded-source loader request journal

#21274 starts with a pure bounded receiver before any native FileLoader work.
Pinned Rust1.100's parser FileLoader has read_file, read_binary_file, file_exists
and current_directory. The final SourceMap is not a full loader request log.
This contract models only a future closed preloaded parser source map, not all
compiler filesystem access, metadata loading, effects or authenticated origin.

## Fixed contexts and source bytes

New ver35_loader_journal accepts exact immutable canonical JSON bytes <=256KiB,
depth8/100000 structural units through ver35_json. Two closed contexts use the
existing SourceMap profile identities: fixed-fixture/ver35_source_fixture with
/input/source-fixture.rs and /input/source_module.rs; core-alloc-v1/wasm_leb128
with /input/codec/src/capabilities.rs and /input/codec/src/lib.rs. Both sources
are required, exact immutable UTF-8 bytes <=8MiB each supplied by a trusted
assembler. Independently recompute original raw SHA256/length without BOM/CRLF
normalization. No caller-defined profile/path/allowlist or host backend.

Exact context fields: schema=ver35-preloaded-source-loader-v1,
scope=parser-file-loader-only, compiler_commit pinned to
0ef1bc386059596dada8fb65b50425aab2ea637a, profile/crate_name as above,
working_directory=/, path_policy=exact-preloaded-map-v1,
binary_policy=deny-all, snapshot=after-run, metadata_loader=not-covered,
capability_verdict/eligibility=not-evaluated,
semantic_completeness=not-established. Additional top fields only sources,
requests and budget_exceeded. sources is an exact two-row fixed-path-order
array of {path,length,sha256}, matching the trusted bytes. All values retain
type-exact schema/counter/bool/string/null checks; canonical ASCII JSON is
sorted keys, compact separators and one terminal LF. Fixed errors, no echo.

## Bounded request records

requests contains0..1024 records indexed contiguously from0. Each has exactly
index,operation,target,result,length,sha256. target is root,module,other or none;
the profile selects which fixed path is root/module independently of source
array order. Never retain arbitrary denied filenames or rendered messages.

| operation | target | result | length/sha256 |
| --- | --- | --- | --- |
| text | root/module | served | exact original target source identity |
| text | other | denied | explicit null/null |
| exists | root/module | present | null/null |
| exists | other | absent | null/null |
| binary | root/module/other | denied | null/null |
| cwd | none | fixed | null/null |

Every other combination refuses, including binary served, text absent, unknown
operations and partial/missing identities. Existence is answered by closed-map
membership without querying the ambient filesystem. Other existence lookups
return absent-from-map and are distinct from unauthorized byte acquisition.
The working directory is a fixed supplied value, not a process/host query.

budget_exceeded is an exact bool. A true value requires the full1024-record
captured prefix and denotes unknown subsequent requests, never a pass. Total
requests after exhaustion are not invented. The native producer must retain
this failure even if compilation later fails; implementation follows separately.

## Pure API and predicate

decode_loader_journal(payload, *, profile, sources) returns frozen journal/
request records after full schema, source correspondence and canonical checks.
It may represent denied reads or a budget-exhausted prefix as explicit data.
require_preloaded_reads with the same fixed inputs additionally refuses any
denied text/binary read or budget exhaustion, and requires at least one served
root, served module and fixed cwd request. Mere existence queries cannot stand
in for loading source. Source and request identities are data supplied under
compiler assumptions, not producer authentication or runtime enforcement proof.

describe returns only journal identity, fixed context and counts of recorded/
served/denied/other-existence/cwd operations plus the budget flag. Preserve
producer_origin not-authenticated, parser_read_scope journal-data-only,
metadata_loader not-covered, semantic/source-loader/dependency completeness
not-established and capability/eligibility not-evaluated. No original source,
raw packets or arbitrary request paths in metadata. Invented valid journals
can satisfy the finite correspondence predicate without any real compiler run.

## Controls and later work

Use inert packets for original UTF-8/BOM/CRLF identities, both contexts, known
and other existence, each denied read, wrong target/result/type/index/identity,
root/module/cwd requirements, budget prefix/exhaustion, immutable records,
canonical/numeric/duplicate/size/depth controls and no host computation. Full
meaningful new-core coverage, Ruff, registry/docs/changelog/lessons and
independent read-only review before push. No executable evasion payload.

Native FileLoader implementation, actual harmless text/binary/include/budget
controls and installed source composition are separate slices. Other compiler
metadata/sysroot/native-library/filesystem accesses, complete module/use/cfg/
dependency/body/effect/native-coverage/evidence/policy/owner closure remain open.
Do not upgrade old SourceMap or import snapshots by implication. F13 unavailable;
no qualified package or registry/key/enrollment/account action. Parent #21256/
#21161/#21158.
