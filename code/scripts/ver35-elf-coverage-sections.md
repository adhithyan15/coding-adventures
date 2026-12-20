# Bounded raw ELF coverage-section data inventory

`ver35_elf_coverage_sections.decode_coverage_sections(payload)` accepts immutable
ELF bytes only. It reuses the unchanged passive Linux/x86_64 loader projection,
then independently reads the original ELF64 little-endian section table. It
never executes/loads the file, invokes LLVM/readelf, reads a host path, follows
a parser/backend override or decompresses/decodes coverage records.

The fixed profile admits at most8MiB original bytes,256 section headers of64
bytes,64KiB name-table bytes,128ASCII characters per name and2MiB aggregate
selected raw payloads. It rejects extended indices/counts, malformed null/header/
string metadata, duplicate names, overlapping file-backed/header extents and
unsupported selected encodings before selected-byte allocation. NOBITS logical
sizes are retained separately from file bytes; virtual mapping is unresolved.
ELF name suffix-sharing is valid and is retained without name normalization.

All declared headers stay in original order with every numeric field and name
offset intact. Selected known roles are `__llvm_covmap`, `__llvm_covfun`,
`__llvm_covdata`, `__llvm_covnames`, `__llvm_covinit` and `__llvm_prf_names`, as
declared in the pinned public LLVM source. Unknown coverage-family namespaces
refuse. Other section headers remain opaque inventory data, including profiling
auxiliaries; they are not silently discarded or interpreted as instructions.

Selected payloads require program-defined file bytes without ELF compression,
executable-section flag or entry stride. Other flags/link/info/address fields
stay retained metadata. The frozen result keeps the exact original file,
passive loader projection, all headers and exact selected bytes/offsets/hashes.
Empty versus absent known roles remain distinct. No role is mandatory at this
inventory stage, and absence is not proof of missing instrumentation or code.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_elf_coverage_sections.py

Independent synthetic complete loader/table/name/payload fixtures exercise real
limits and+1, suffix sharing, all header/index/namespace/encoding/range/overlap/
NOBITS boundaries, immutable retention and no host services. None of these
fixtures is executed. The older loader still ignores section-table declarations
exactly as before; the new profile adds separate inventory admission only.

Controls use direct byte fixtures and fixed refusals without replacing imported
functions or interpreter services (CI-S16/#21985). The source has no host-service
operation; these unit tests do not establish runtime denial of ambient services.
Allocation ordering is also reviewed directly rather than adding a parser hook.

See [VER35dx](../specs/VER35dx-raw-elf-coverage-section-data.md) and #21405.
This is section-table-declared file data, not a complete instruction/function/
coverage mapping universe. Raw mapping version/records, runtime registration,
filename decompression, source/effect/capability honesty, authenticated origin
and eligibility remain unadmitted or unresolved. JSON3.1.0 does not identify the
raw binary mapping version. Keep #21303 open for separate raw-record decoding
and reconciliation with owned exports. No provider/executor/store adoption,
candidate execution, registry/key/account/enrollment/F13 or release qualification.
