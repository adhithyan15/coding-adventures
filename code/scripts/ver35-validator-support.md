# Pinned validator support snapshots

ver35_validator_support.py captures the actual immutable bytes of the fixed
Rust1.100.0 x86_64 validator harness and its28 prebuilt support libraries.
The application supplies trusted expected hashes; package metadata cannot
select the support profile, harness source or accepted library roles.

    python3 -I /trusted/main/code/scripts/ver35_validator_support.py \
      --pins /trusted/application/validator-support-pins.json
    python3 -m unittest discover -s code/scripts/tests -p test_ver35_validator_support.py

The pin record uses schema ver35-validator-support-pins-v1, target
x86_64-unknown-linux-gnu, rust_version1.100.0, an absolute artifact_root,
harness_sha256 and libraries mapping each fixed role to path and sha256.
Paths are canonical relative names ending in the role's Cargo rlib basename.
Only the trusted repository's runtime_capability.rs harness is selected.

Descriptor-based reads reject symlinks, hardlinks, special files, replacement,
growth and byte-limit violations. The application must make private copies
when its trusted shared cache contains hardlinked aliases. Limits are64KiB
for pins,256KiB for the harness,64MiB per library and128MiB total libraries.
Duplicate JSON fields, unknown roles/profiles and identity drift refuse.

The Python API returns frozen bytes and a canonical path-free catalog whose
identity is stable across relocation. The CLI emits only diagnostic metadata.
This adapter never invokes Cargo, interprets Rust metadata or executes native
output. The ar prefix check is preliminary framing, not metadata validation.

Caller-pinned prebuilt inputs remain a trust precondition. Hashes capture
identity without authenticating source, compiler or prior build conditions.
Reports retain eligibility not-evaluated and source_binding not-established.
Installed-validator linking/execution, authenticated tools, complete static
analysis, generated interfaces and independent evidence binding remain required.
F13 stays unavailable. See VER35q and #21216; persistence should reuse CAS02.
