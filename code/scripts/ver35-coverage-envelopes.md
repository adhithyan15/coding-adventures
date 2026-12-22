# Bounded raw LLVM coverage-envelope data

`ver35_coverage_envelopes.decode_coverage_envelopes(payload)` re-admits original
ELF bytes through the passive section inventory and independently frames the
classic Linux/x86_64 LLVM module/function sections. It executes no binary,
loader or LLVM parser and accepts no caller version, parser, path or limits.

The fixed raw format is LLVM CovMapVersion::Version7 (stored word6), distinct
from the JSON export version. Module records retain their16-byte headers and
opaque filename payloads. Dedicated function records retain packed28-byte V3
headers, original reference bits and opaque mapping bodies. Zero NRecords in
modern module headers is not a zero-function claim. Duplicate references and
empty mapping bodies stay explicit data; no silent semantic deduplication.

The profile requires the three nonempty classic section roles, exact declared
alignment and zero present alignment padding. It permits omitted final padding
without reading beyond section end. Newer selected coverage families refuse
even if empty. Full header/body/padding framing and all aggregate checks pass
before filename/function body copies. Original ELF/section/header/body bytes,
file/section offsets and padding remain retained in frozen records.

Bounds are64 module records,4096 function envelopes,64KiB per filename/mapping
blob,512KiB aggregate filenames,1MiB aggregate mapping bodies and64KiB opaque
profile names, within the unchanged8MiB ELF/2MiB selected-section profile. The
combined maxima fit the outer byte cap. Descriptions render opaque64-bit fields
as fixed16-digit hexadecimal strings, preventing JSON consumers from silently
rounding them. Those fields are unresolved references, not authenticated names.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_coverage_envelopes.py

Independent synthetic complete ELF/section/envelope fixtures exercise actual
limits and+1, combined maxima, omitted/partial/full padding, truncation,
unsupported fields/versions/roles, immutable retention and fixed diagnostics.
They are never executed. Controls change no imported functions or global
limits (CI-S16). Unit checks do not prove runtime denial of ambient services.

See [VER35dy](../specs/VER35dy-raw-coverage-envelope-data.md) and #22005.
This is structural framing of section-declared data. Filename/profile-name
decompression, reference resolution, counter/region decoding, complete function/
instruction/mapping universes, actual source spans, source/native/production
binding, compiler/SDK origin, effects, capability verdict and release eligibility
remain unadmitted or unestablished. No executor/store/provider adoption, native
or candidate execution, registry/key/account/enrollment/F13 or qualification.
