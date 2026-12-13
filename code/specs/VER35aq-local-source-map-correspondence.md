# VER35aq — Local compiler source-map byte correspondence

#21258 is a bounded prerequisite for #21256/#21161, after the VER35ao
construction controls. Specify and implement a pure receiver before native
production. A SourceMap snapshot is neither a complete loader audit nor an
authenticated compiler/dependency/import/effect receipt.

## Pinned source and scope

Rust1.100 commit0ef1bc386059596dada8fb65b50425aab2ea637a computes
SourceFile.src_hash on original bytes, before normalize_src strips one leading
UTF-8 BOM and changes CRLF to LF (leaving lone CR). SourceFile.src contains
normalized UTF-8; unnormalized_source_len retains the original length.
Linux defaults src_hash_algorithm to MD5, which is not this contract. A future
fixed native producer must select SourceFileHashAlgorithm::Sha256 in its
reviewed compiler configuration and verify the actual returned hash kind.
Do not claim a default checksum or normalized text authenticates raw input.

SourceMap also contains imported and virtual sources, and load_binary_file
can create text-like source records for binary inclusion. This first receiver
only compares the two known local text sources at one after-analysis snapshot.
It does not distinguish all binary-loader paths, audit future reads, establish
which module/import uses a file, resolve aliases/cfg/explicit std/dependencies,
or bind the compiled output. Those remain #21256; counts/indices below preserve
unprojected records instead of silently treating them as analyzed.

Pinned reference: rustc_span/src/lib.rs (SourceFile::new and normalize_src),
rustc_span/src/source_map.rs (FileLoader, load_file/load_binary_file, files),
rustc_interface/src/interface.rs (Config.file_loader/SourceMapInputs), and
rustc_session/src/config.rs (src_hash_algorithm) at the exact commit above.
Native API changes, isolated producer fixtures and installed composition are
separate work. No native implementation or source claim is added here.

## Trusted caller and closed contexts

New decode_source_map(payload, *, profile, sources) accepts exact immutable
bytes plus a trusted explicit profile and an independently admitted exact
dict mapping the following absolute image paths to original immutable bytes:

- fixed-fixture: crate ver35_source_fixture, exactly
  /input/source-fixture.rs and /input/source_module.rs;
- core-alloc-v1: crate wasm_leb128, exactly
  /input/codec/src/capabilities.rs and /input/codec/src/lib.rs.

The profile is never chosen from candidate metadata. The future core assembler
must select these bytes only after the separate fourteen-source/seventeen-
member admission; this pure receiver has no Git/filesystem/CLI/backend and
cannot establish source origin. An invented but matching packet stays data.
Each source is at most8MiB, total16MiB, strict UTF-8; no arbitrary filenames,
dict/byte subclasses or source-provider callbacks. Empty valid UTF-8 is data,
not evidence that a Rust crate/module compiled. Recompute raw SHA256/length
and the normalized SHA256/UTF-8 byte length independently, without changing
the caller's mapping. Remove at most one initial BOM; preserve any later BOM
and lone CR. No text or raw source bytes are returned in diagnostic summaries.

## Canonical packet v1

ver35-local-source-map-v1 has exactly these top fields:
schema, scope=local-text-source-map-snapshot, snapshot=after-analysis,
compiler_commit (the pinned40hex above), target=x86_64-unknown-linux-gnu,
edition=2021, optimization=opt-level-0, panic=abort, profile, crate_name,
hash_algorithm=sha256, normalization=utf8-bom-crlf-v1,
capability_verdict=not-evaluated, eligibility=not-evaluated,
semantic_completeness=not-established, files,
unprojected_imported_indices and unprojected_virtual_indices.

files has exactly two rows in lexicographic path order. Each row has exactly
index (compiler-local source-map slot), kind=local-text, path (fixed above),
raw_length, raw_sha256, normalized_length and normalized_sha256. Lengths are
type-exact integers within the source bound; hashes are lowercase64hex and
must equal the independently recomputed source identities, not just each
other. No nullable, floating, boolean, negative or unknown representations.

The imported and virtual fields are sorted unique integer arrays. Along with
the two distinct local row indices, they partition every contiguous slot
0..N-1 exactly once, N<=4096. Refuse missing, duplicate, overlapping, unordered
or out-of-range slots. Array slots preserve unknown scope; they are not an
analysis of those source records or external crate contents.

Reuse ver35_json.decode_json with64KiB payload, depth4 and16384 structural-
node ceilings before standard parsing. Refuse duplicate fields, non-UTF8,
floats/nonfinite values, excessive numbers/structure and every unknown field,
kind/context/profile/algorithm/version. Require byte-for-byte canonical
json.dumps(sort_keys=True,separators=(",",":"),ensure_ascii=True) plus one LF.
Whitespace variants, alternate number/string escapes, trailing data or absent
LF cannot create another spelling of an accepted packet. Fixed refusal text
must contain neither producer data nor local/caller paths.

## Immutable result, controls and limits

Return frozen LocalSource and LocalSourceMap values with tuple rows/indices,
canonical bytes and a metadata-only describe(). Report packet identity, local
source count and unprojected imported/virtual counts. Keep correspondence
matched-data-only, producer_origin not-authenticated, source_loader_coverage
not-established, compiled_imports not-projected, dependency_closure and
semantic_completeness not-established, capability/eligibility not-evaluated.
Constructing a data object directly cannot mint a verification token.

Controls cover both explicit contexts, original/normalized identity (BOM,
CRLF, lone CR, multibyte/empty input), no input mutation/host acquisition,
type/path/profile/field/context/hash/length changes, slot completeness and
budget refusals, malformed/noncanonical JSON, frozen results and truthful
zero-unprojected summaries. Meaningful branch coverage, Ruff, standard-library-
only unit tests, always-running registry wiring, docs/changelog/lessons and
independent read-only security review precede warehouse push/PR.

No source-module/compiled-import closure, native producer coverage, evidence
truth, publication/approval policy, registry sender or hardware/key operation
is introduced. F13 remains unavailable even for a fabricated matching packet
whose two unprojected arrays are empty.
