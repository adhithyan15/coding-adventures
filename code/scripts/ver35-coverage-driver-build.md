# Separate instrumented producer build

`ver35_driver_build.build_definition_coverage_driver` reuses the exact admitted
trusted definition-driver source, compiler metadata/support and existing
isolated native build lifecycle. It creates a separate coverage build role;
production source, argument vectors, public build roles and metadata remain
unchanged. No caller source, flag/profile or output-path override is accepted.

The closed coverage build changes stripping to none and requests LLVM source
coverage. Source/sysroot/compiler/linker inputs, opt0/unwind/metadata context,
private compiler dependencies, frame/ELF limits and verified cleanup retain
their existing policies. Bootstrap is scoped to the trusted build command.
The output executable is never run by this entry.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_coverage_driver_build.py

Its schema and artifact identity are separate. Metadata records only requested
line instrumentation, uninspected mapping and unmeasured coverage, with a
distinct-build relation to production. Source identity and successful compile
cannot prove production correspondence, compiler honesty, measurement origin
or qualification. Detailed ELF/build data belongs in local evidence storage.

Auxiliary LLVM tools require a separate admitted root. Installing their
component into the selected compiler sysroot adds files that its strict layout
rightly refuses; preserve that compiler policy rather than silently widening
it. Profile capture, matching LLVM processing and actual native measurements
follow separately. F13 remains unavailable; no package code or instrumented
output executes and no registry/key/account operation is performed.

See [VER35bm](../specs/VER35bm-instrumented-producer-build.md) and #21292.
