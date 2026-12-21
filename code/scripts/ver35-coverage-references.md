# Raw reference correspondence keeps shared byte groups

`ver35_coverage_references.correlate_coverage_references(payload)` accepts
original immutable ELF bytes and re-admits both unchanged filename and profile-
name decoders. No DTO, parser, path, hash provider, version or limit option.

The pinned legacy LLVM lookup format uses the established MD5 implementation's
low64 little-endian word. This is format interoperability, not authentication.
FilenamesRef applies to the complete **encoded** filename region, including its
prefixes and compression bytes; NameRef applies to each exact opaque name.
The separate SHA256 identities identify actual retained bytes. An unavailable
legacy implementation refuses with fixed text and no fallback.

Each filename/name key gets one exact-byte group with all original occurrence
indices. Identical duplicates remain explicit; a key with conflicting distinct
bytes refuses. Every raw function envelope must find both groups. Function
links contain group indices, so4096 records and4096 name occurrences do not
multiply into millions of candidate entries. All earlier byte/population caps
remain; at most64 filename occurrences,4096 name occurrences and4096 links.
No table/name rescan per function or repeated candidate lists in descriptions.

Frozen original/derived views preserve tables, names, raw envelopes, duplicate
records, opaque FunctionHash and mapping bodies. Fresh descriptions retain
byte identities, portable16-hex keys and group/record indices without plaintext
names. The raw record population is distinct from semantic function selection:
this receiver does not apply LLVM's later dummy replacement/deduplication.
It grants no file capability and performs no path resolution.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_coverage_references.py

Independent fixtures cover pinned known-answer lookup words, encoded literal/
zlib filename distinction despite equal labels, binary/duplicate names, shared
tables, missing references, opaque zero/max hashes, immutability/privacy,
closed APIs, actual maximum distinct groups and maximum shared fan-in with
linear output cardinality. An owned index primitive's literal-key conflict
control tests byte agreement without generating a real hash collision or
injecting/replacing the production hash function (CI-S16). Coverage of an
unavailable implementation depends on that platform condition; passing normal
tests does not claim that failure path was exercised.

See [VER35eb](../specs/VER35eb-raw-reference-correspondence-data.md), #22009 and
pinned [CoverageMappingReader.cpp](https://github.com/rust-lang/llvm-project/blob/0a5579eb649d3634a9c30ac873300cc2944fa070/llvm/lib/ProfileData/Coverage/CoverageMappingReader.cpp#L707).
Virtual file IDs, counters/expressions/regions, semantic function/dummy selection,
exact source spans, complete mapping/function/instruction universes, source/
native/SDK/tool/evidence binding, authenticated origin, complete effects,
capability and eligibility remain unestablished or unevaluated. No native
parser/program, executor/store/provider adoption, registry/key/account/enrollment/
F13 or package qualification operation.
