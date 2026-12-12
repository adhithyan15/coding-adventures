# Installed codec validator linking

ver35_installed_validator.py admits the installed codec archive against the
selected raw Git source, snapshots the caller-pinned validator support profile,
and compiles/links only inside two distinct offline constrained guests.

    python3 -I /trusted/main/code/scripts/ver35_installed_validator.py \
      --package code/packages/rust/wasm-leb128 --version VERSION \
      --source-revision COMMIT --artifact /candidate/codec.crate \
      --git-dir /trusted/repository.git --toolchain /trusted/rust-1.100.0 \
      --support-pins /trusted/application/validator-support-pins.json
    python3 -m unittest discover -s code/scripts/tests -p test_ver35_installed_validator.py

The first guest compiles only the admitted immutable source bytes. The second
links that exact returned rlib in the installed-package role, the pinned harness
and support bytes, and the archive's exact required_capabilities.json. Extern
paths and Rust/GNU-BFD flags are fixed; dependency metadata search stays inside
the staged support directory. No candidate Cargo, build script, host compiler,
metadata tool or native loader is invoked.

Inputs are immutable image members. Existing no-network, nonroot, capability
drop, read-only root, cleared environment, deadline, resource bounds and exact
owned-resource teardown remain required. Only the installed-validator profile
has an 8 MiB decoded output / 12 MiB transport ceiling; previous profiles retain
512 KiB / 1 MiB. The real diagnostic linked a 5.6 MiB stripped executable within
the existing 16 MiB noexec output tmpfs and passed passive ELF admission.

Returned records bind actual staged byte identities and output diagnostics.
The produced executable is never run by this entry. Independent outer capture
must consume the same immutable bytes in a later composition; a successful link
does not establish runtime capability behavior. Compiler/exporter output is
untrusted data, not an authenticated receipt. Support/source/tool provenance,
complete static analysis, generated interfaces, semantic trace policy and owner
approval remain unresolved. Eligibility stays not-evaluated and F13 unavailable.
See VER35r and #21217. Future persistence uses CAS02; qualified executor
integration reuses KILN07 contracts.
