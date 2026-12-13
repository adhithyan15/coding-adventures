# VER35bm — Separate pinned instrumented producer build

#21292 follows the pure VER35bl summary receiver. Add a closed instrumented
build of the exact admitted trusted definition-driver source, before any
profile capture or measurement. Preserve the existing production source,
build arguments, staging, native frames, public APIs and metadata unchanged.
An instrumented ELF is a different artifact and never substitutes for the
production build's identity, semantics or qualification.

## Closed build role

New ver35_driver_build.build_definition_coverage_driver takes only the existing
explicit trusted toolchain, metadata/support pins, source_sha256 and optional
trusted Docker injection. Private profile definitions-coverage selects the
same fixed DEFINITION_SOURCE and /input/definition-driver.rs as definitions,
new compiler case trusted-definition-coverage-build, and fixed output
/out/definition-driver.coverage. No caller source/profile/flags/path override.

Reuse exact source/metadata/support admission before tools, immutable retained
bytes,384file/1GiB trusted-build staging limits, pinned LLVM linker input,
offline/nonroot/no-host-mount/read-only/no-new-privileges runtime, output/frame/
deadline bounds, ELF projection and scoped verified cleanup. Existing selected
sysroot includes the profiler_builtins runtime; do not broadly add files or
raise budgets to hide an unsupported toolchain. Source64KiB and native8MiB/
transport12MiB caps remain unchanged. Build only trusted producer code and
never run the produced instrumented ELF or package source in this slice.

## Explicit fixed argument differences

Extend DRIVER_BUILDS with this single case. Use exactly the production
definition-driver crate name, edition, metadata, unwind policy, opt0, debuginfo0,
prefer-dynamic, fixed external private compiler metadata including rustc_hir,
sysroot and linker/dependency paths. The only compilation-policy differences
are replace strip=symbols with strip=none and add -C instrument-coverage.
Source input is identical; only the output role/path changes. No branch
instrumentation option, environment feature injection or generic RUSTFLAGS.
RUSTC_BOOTSTRAP remains scoped to this one trusted build command and is not
propagated into runtime/package compilation. Production argument vectors and
all runtime profile vectors must stay byte-equivalent to their prior forms.

Use the standard native build transport and ELF checks. Result schema
ver35-definition-coverage-driver-build-v1 and driver_kind
instrumented-local-definition-extractor stay distinct. Only this profile adds
instrumentation_request rust-llvm-line-only-v1, coverage_mapping not-inspected,
measurement_status not-measured and production_artifact_relation
distinct-build-profile. Keep diagnostic_only true, source correspondence
not-established, build receipt not-authenticated and capability/eligibility
not-evaluated. Source identity and requested flags alone do not prove mapping,
native coverage, semantics, owner approval or exact production correspondence.

## Controls and actual build

Use inert source/metadata/support fixtures and fake guest compilation for
explicit argument differences, fixed paths/source identity and no overrides,
original production argument/metadata preservation, source admission before
tools, retained bytes after replacement, staging limits, build/ELF/transport/
runtime/cleanup failures and fixed private errors. Run meaningful coverage,
full VER35/registry tests, Ruff/docs/lessons/changelog and independent exact-head
review. Perform one actual pinned offline instrumented build; retain raw frame
and output privately, report only bounded conclusions. No execution/profile
capture or native coverage pass is implied by compilation success. Later
bounded profile transport, exact LLVM tools, isolated merge/export and actual
measurement need separate committed specs. Preserve all existing unknowns.
F13 unavailable; no executable evasion payload, registry, hardware-key/account/
enrollment operation or package qualification. Parent #21158/#21161/#21184/
#21286.
