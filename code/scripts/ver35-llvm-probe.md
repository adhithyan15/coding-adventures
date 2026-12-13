# Isolated LLVM version context

`ver35_llvm_probe.probe_llvm_versions` accepts only the trusted toolchain,
external LLVM pins/root and optional Docker adapter path. It owns admission
of the three retained LLVM resources, snapshots the compiler with its exact
commit guard and requires the actual compiler LLVM bytes and identity to match
the pinned library. The image uses that single shared-library copy and two
fixed retained tool executables; final ordinary image budgets still apply.

The existing offline compiler lifecycle runs only `llvm-profdata --version`
and `llvm-cov --version` in separate nonroot, read-only contexts using one
immutable image. Command-local `LD_LIBRARY_PATH` selects the compiler library.
Both commands must return status0, the exact expected pinned version banner,
and no stderr/artifact. Version cases cannot be Rust compilation or
instrumented profile-capture cases. Previous production scripts/commands are
unchanged. Cleanup/image identity is required even after refusals.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_llvm_probe.py

Descriptions preserve the original opaque admission report and add finite
observed expected-version and exact admitted library-byte correspondence.
The ordinary `tools` catalog describes compiler runtime assets; auxiliary
executable identities remain in the separate `llvm_inputs` role catalog.
This relies on existing trusted immutable host/tool/adapter preconditions and
does not authenticate binary origins or reproduce tools from source.

There is no source/profile/native artifact input or command override. No
profile parser runs here, no native coverage is measured, and production
coverage, semantic completeness and capability/release eligibility remain
unestablished/unevaluated. Matching isolated merge/export is subsequent work;
F13 is unavailable.

See [VER35bq](../specs/VER35bq-isolated-llvm-version-context.md) and #21292.
