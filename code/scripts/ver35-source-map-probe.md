# Pinned native source-map fixture production

ver35_source_map_probe.py composes the existing inventory/MIR native premises
with five separately isolated fixed source-map roots. It reuses the same
reviewed driver source, build/metadata/support selection and runtime tool
snapshots. Native identity and ELF projection must agree with the passed
inventory/MIR records before any source-map root. No installed source or
caller source/command/algorithm selection is accepted.

    python3 -I /trusted/main/code/scripts/ver35_source_map_probe.py \
      --toolchain /trusted/rust-1.100.0-x86_64-unknown-linux-gnu \
      --metadata-pins /trusted/policy/compiler-metadata-pins.json \
      --support-pins /trusted/policy/compiler-support-pins.json \
      --source-sha256 EXPECTED_REVIEWED_DRIVER_SOURCE_SHA256
    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_source_map_probe.py

The fixed source mode selects actual compiler SHA256 hashing before parsing.
It captures local real SourceMap raw hashes/original lengths and separately
hashes normalized text, while preserving imported/virtual slots as unprojected.
An exhaustive pinned filename-kind match, fixed root/module paths, actual hash
kind, source/count budgets and complete record construction precede output.
Only closed strings and checked lowercase hex enter canonical JSON.

The positive fixture contains a BOM, CRLF, UTF-8 module text and a formatting
macro. The application independently checks its bounded packet against the
two exact original fixture byte strings using VER35aq. Successful framing by
itself is insufficient. Separate roots require specific refusals for a third
source, deliberate MD5 mode,8MiB+1 original source bytes and an E0308 type
mismatch. The first two refuse7, source-byte budget refuses8, type error1;
all require empty stdout/no artifact and the expected diagnostic. Generic
errors/crashes or unknown mode cannot satisfy a control. No input code runs.

Fourteen total frames include the prior one build/eight inventory/MIR premises
and five source-map roots. Each root keeps existing immutable file/byte/tool
reservations, offline/nonroot/read-only/no-host-mount settings, bounded noexec
output and verified teardown. Complete tool snapshots must agree. Detailed
local records retain native/fixture/packet/output identities and exact image/
invocation/script/stream context; they are unauthenticated diagnostics.

SourceMap is one snapshot, including binary-load representations. It does not
audit all loader/binary/future reads, bind module/import/alias/cfg/dependency
semantics, authenticate compiled output or certify an installed package.
Native coverage remains unmeasured, and the actual byte-budget control does
not exercise the separate4096-slot branch. All summaries keep capability and
eligibility not-evaluated and semantic completeness not-established. Installed
core/alloc composition and full closure remain under #21256/#21161. F13 stays
unavailable. See [VER35ar](../specs/VER35ar-native-source-map-fixtures.md).
