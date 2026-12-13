# Fixed definition coverage capture

`ver35_definition_coverage.probe_definition_coverage` accepts the existing
trusted toolchain, compiler metadata/support pins and fixed producer-source
digest. It accepts no package source, artifact, restored report, command or
profile override. The application runs the original production definition
probe, separately builds the instrumented producer and collects profiles for
the four original definition controls in separately cleaned offline roots.

Both ELF roles and their source/tool/build contexts are checked from this
invocation's owned bytes. Each instrumented run stages the retained instrumented
ELF and original fixed fixture. It uses the original native arguments and
output paths; only that command receives the fixed `LLVM_PROFILE_FILE`.
Production scripts, framing, commands and result metadata keep their prior
bytes and behavior. The session's closed capture mode refuses other cases.

Ordinary output keeps its aggregate limit and fixed-case classifier. A
separately bounded nonempty opaque profile uses the independent frame receiver;
missing profiles or unconfirmed teardown refuse. Every ordinary case record,
invocation and runtime tool context must match the corresponding production
run. Raw profiles live separately from those ordinary records and retain their
unvalidated-format state. No parser runs on the host.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_definition_coverage.py

The ten actual frames comprise the production build plus four runtime controls,
one separate instrumented build and four instrumented controls. This finite
comparison establishes no authenticated receipt, production-artifact coverage,
complete producer-mode coverage or capability honesty. Coverage stays
**not-measured** pending isolated matching LLVM processing; semantic completeness
and release eligibility stay unestablished/unevaluated. F13 is unavailable.

See [VER35bo](../specs/VER35bo-instrumented-definition-runtime.md),
[frame data](ver35-coverage-frame.md) and #21292.
