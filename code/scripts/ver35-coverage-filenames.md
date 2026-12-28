# Raw coverage filename strings are labels

`ver35_coverage_filenames.decode_coverage_filenames(payload)` re-admits original
ELF bytes through the unchanged raw Version7 envelope profile. It decodes each
module's filename-string payload from the pinned public LLVM format, using
canonical bounded unsigned64-bit prefixes and literal or ordinary zlib data.
There is no caller parser, inflater, directory, backend or limit option.

Every table declaration and aggregate byte/count budget passes before the
first decompressor is created. Zlib receives a declared-size+1 output ceiling;
exact length, end-of-stream and no unused/unconsumed bytes are required. The
decoder never calls an unbounded flush or accepts a dictionary, alternate
codec, concatenated stream or trailing data. Literal mode also consumes its
complete declared extent.

Per module, bounds are256 labels and64KiB decoded bytes; aggregate bounds are
4096 labels and512KiB. Labels have at most4096 raw bytes, strict UTF8 and no
NUL. Empty and duplicate labels remain in original order. Entry0 is a reported
compilation-directory label, not a granted root; later entries are reported
filename labels. No joining, normalization, existence check or host lookup
occurs. Decoding `a/../b` does not create a file capability.

Frozen records retain original envelopes, encoded tables, exact decoded buffers,
prefix fields/mode and ordered immutable label bytes. Fresh descriptions hash
labels instead of exposing plaintext and distinguish the original encoded
identity from the derived filename-string view. Neither identity authenticates
the producer, source files or compiler.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_coverage_filenames.py

Independent fixtures cover both modes, literal malformed prefixes, actual
per-label/count/decoded-byte/aggregate and combined maxima, exact consumption,
false sizes, corrupt/incomplete/dictionary/concatenated/trailing/over-output
streams, UTF8/NUL/empty/duplicate labels, immutable identities and closed APIs.
Controls change no imported functions or global limits (CI-S16). Tests do not
establish runtime denial of ambient host services.

See [VER35dz](../specs/VER35dz-raw-coverage-filename-data.md) and #22007.
Profile-name/symbol decoding, reference resolution, effective display paths,
counter/region semantics, exact source spans, complete universes, source/native/
SDK binding, authenticated origin, effects and eligibility remain unestablished
or unevaluated. This data decoder executes no binary/native LLVM parser and
adopts no executor/store/provider, registry/key/account/enrollment/F13 operation
or package qualification.
