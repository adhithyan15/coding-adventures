# Installed validator outer diagnostic

ver35_installed_capture.py composes exact installed archive/source admission,
caller-pinned validator support, two offline guest build phases, byte-preserving
native capture and strict single-subject trace framing.

    python3 -I /trusted/main/code/scripts/ver35_installed_capture.py \
      --package code/packages/rust/wasm-leb128 --version VERSION \
      --source-revision COMMIT --artifact /candidate/codec.crate \
      --git-dir /trusted/repository.git --toolchain /trusted/rust-1.100.0 \
      --support-pins /trusted/application/validator-support-pins.json
    python3 -m unittest discover -s code/scripts/tests -p test_ver35_installed_capture.py

The linked artifact's canonical bounded stream record is verified before its
immutable bytes go directly to capture_native_bytes. No temporary subject path
is written and re-opened. Passive ELF/hash/dependency admission happens before
outer tools; the existing fixed argv, trusted runtime snapshot and independent
tracer lifecycle stage and execute the same subject only inside the offline
outer root. The original native path entry remains a hardened snapshot adapter.

The trace's exact identity is rechecked before every record is structurally
accounted for from the expected exec through normal exit. Output keeps the
build/capture records and a distinct framing summary. A candidate TAP line or
arming marker does not supply independent authority.

A real diagnostic compiled/linked the admitted installed package, captured its
5.6 MiB validator from exec, and framed 123 syscall records through exit0. The
trace includes runtime/bootstrap filesystem, randomness and policy setup calls;
framing does not approve their semantics or prove library purity. Both
eligibility and capability_verdict remain not-evaluated. Raw outputs remain
diagnostic data and build receipts remain not-authenticated. Tool/support
provenance, complete static/generated-interface analysis, startup semantics,
declared/static/observed agreement and owner approval remain open. F13 stays
unavailable. See VER35s and #21219; future persistence reuses CAS02.
