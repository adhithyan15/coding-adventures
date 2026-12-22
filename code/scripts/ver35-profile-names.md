# Raw profile names remain byte labels

`ver35_profile_names.decode_profile_names(payload)` re-admits original immutable
ELF bytes through the unchanged raw Version7 envelope profile. It independently
decodes the pinned public LLVM instrumentation name format. There is no DTO,
path, parser, inflater, backend, version or limit option.

Each block has canonical unsigned64 decoded/compressed-size prefixes, a literal
or ordinary zlib body and any actually present zero padding. All block/wire and
aggregate declared-byte plans pass before the first inflater. Zlib has an
explicit declared-size+1 ceiling, exact size/end-of-stream and no unused or
unconsumed input. No unbounded flush, dictionary, alternate codec, trailing or
concatenated stream is accepted inside a declared body. Separate framed blocks
are retained individually. Padding has no invented alignment.

Fixed caps:64 blocks,64KiB decoded per block,512KiB total decoded,1024 names per
block,4096 total names and4096 bytes per name. All decoded population checks
finish before name slicing; each name length passes before its slice. The
unchanged64KiB wire-section cap also bounds headers, encoded bodies and padding.

Byte0x01 separates names; empty leading/interior/trailing names refuse, matching
the native symbol-name admission guard. Nonempty names remain opaque bytes,
including invalid UTF8, embedded NUL, duplicates and path-like strings. Zeros
inside a declared body are distinct from padding after it. No UTF8 decoding,
demangling, deduplication, path normalization or file lookup occurs. Names grant
no file capability. Their count does not establish a semantic function count or
correspondence with the separately retained raw function envelopes.

Frozen records preserve original section offsets, header/body/padding, encoded
block bytes, exact derived buffers, declarations and immutable ordered names.
Fresh descriptions hash names instead of exposing plaintext and distinguish
original versus derived identities. Neither identity authenticates a producer
or binds source/SDK/tool/evidence to execution.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_profile_names.py

Independent fixtures cover both modes, arbitrary padding, duplicate/binary
names, malformed integer/wire framing, corrupt/incomplete/dictionary/trailing/
concatenated/over-output streams, real individual/aggregate caps and+1, combined
maxima within the wire cap, closed APIs, immutability and private descriptions.
The literal maximum shares the wire budget with its header; full64KiB decoded
block positives use compression. Later-invalid premises verify planning/population
order without changing imported code or constants (CI-S16). These controls do
not establish runtime denial of host services.

See [VER35ea](../specs/VER35ea-raw-profile-name-data.md), #22008 and pinned
[InstrProf.cpp](https://github.com/rust-lang/llvm-project/blob/0a5579eb649d3634a9c30ac873300cc2944fa070/llvm/lib/ProfileData/InstrProf.cpp#L573)
and [InstrProf.h](https://github.com/rust-lang/llvm-project/blob/0a5579eb649d3634a9c30ac873300cc2944fa070/llvm/include/llvm/ProfileData/InstrProf.h#L647).
Reference resolution, filename decoding, counters/regions, exact source spans,
complete mapping/function/instruction universes, source/native/SDK binding,
authenticated origin, complete effects, capability and eligibility remain
unestablished or unevaluated. This decoder executes no binary/native LLVM parser
and adopts no executor/store/provider or registry/key/account/enrollment/F13/
package qualification operation.
