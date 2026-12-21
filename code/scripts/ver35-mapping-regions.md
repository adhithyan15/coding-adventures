# Complete region byte framing remains data

`ver35_mapping_regions.decode_mapping_regions(payload)` accepts original
immutable ELF bytes and re-admits unchanged corrected mapping prefixes and
every earlier bound. No DTO, parser/backend, path, source provider, version or
limit option. Pinned raw Version7 is the only admitted profile.

Virtual IDs index the prefix map; the map contains **unaltered** raw filename
indices. With table[CWD,first,last] and map[1,2], virtual0 selects raw1/first
and virtual1 selects raw2/last. Expansion IDs index the virtual map too. CWD0
refusal never rebases raw indices. No file lookup, normalization or authority.

Decode one counted region subarray per virtual file and consume its complete
tail. Zero arrays/counts remain data. No trailing zeros/padding inside DataSize,
unknown-kind skipping or accepted partial tail. Canonical integers, unsigned32/
small field caps, minimum wire extents and at most4096 regions per function/
16384 total pass before any region record or slice is materialized. A second
bounded linear scan reads the same immutable tails. All previous byte/raw-
record/prefix limits remain.

Retain exact combined words and code/skipped/expansion/branch/gap/MCDC decision/
branch encodings. Counter terms stay symbolic with declared expression-ID
bounds. Expansion targets are in-range virtual IDs without propagation. MCDC
raw branch parameters are condition/true/false plus-one IDs, with separately
derived minus-one values; decision parameters are bitmap-index/condition-count.
These fields do not validate graph/bitmap/profile correspondence.

Retain encoded delta/column/line-length/end-word fields and separately derived
native-style ranges. Line bases reset per subarray; uint32 accumulation/end
overflow and reversed ranges refuse. End-column bit31 marks a code gap; other
kind/gap combinations are unsupported in this writer-compatible narrow profile.
Column0/0 maps to the whole-line1/UINT32_MAX sentinel. Line0 or large columns
are reported data, unbound to actual source bytes or characters.

Frozen batches retain original prefixes/tails, every raw function/region in
order, counts, mapping-relative offsets/exact region slices, both index spaces,
symbolic terms, expansion/MCDC fields and encoded/derived coordinates. Fresh
descriptions expose identities/indices/fields without plaintext names. Complete
supported framing does not establish complete code enumeration or semantics.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_mapping_regions.py

Independent fixtures include literal kind/index words, all region kinds, extra
fields and boundaries, zero/multiple subarrays, reset line bases, malformed
canonical/overflow/truncated words, exact consumption, coordinate/sentinel/gap
controls, actual individual/aggregate caps and+1, combined4096-record/prefix/
region maxima, immutable/private identities and closed APIs. No imported-state
or limit changes/test hooks (CI-S16), native parser or program execution.

See [VER35ed](../specs/VER35ed-raw-mapping-region-data.md), #22011 and pinned
[reader](https://github.com/rust-lang/llvm-project/blob/0a5579eb649d3634a9c30ac873300cc2944fa070/llvm/lib/ProfileData/Coverage/CoverageMappingReader.cpp#L238)
and [writer](https://github.com/rust-lang/llvm-project/blob/0a5579eb649d3634a9c30ac873300cc2944fa070/llvm/lib/ProfileData/Coverage/CoverageMappingWriter.cpp#L202).
Expression/operator graph consistency/evaluation, live counter/profile binding,
expansion propagation, MCDC graph/bitmap binding, dummy/semantic function
selection, source spans, independently complete universes, source/native/SDK/
tool/evidence binding, effects, origin, capability and eligibility remain
unestablished or unevaluated. No executor/store/provider adoption, registry/key/
account/enrollment/F13 or package qualification operation.
