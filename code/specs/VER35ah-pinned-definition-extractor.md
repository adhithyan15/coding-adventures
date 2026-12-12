# VER35ah — Pinned typed definition extractor and fixed fixtures

Prerequisite #21240 for #21236, following VER35aa/ag. Build a second fixed
trusted driver with the existing VER35ac/ad offline builder, then exercise
only fixed fixtures through VER35af's ordinary runtime staging. Preserve the
original candidate-free count probe and its public API. This slice does not
admit installed sources or establish semantic completeness or qualification.

VER35ai extends only context selection and application composition: the same
native binary may accept the single closed installed-codec literal, while no
arguments preserve the fixed fixture behavior. The original ah slice did not
include that installed composition. All bounds and diagnostic limits remain.

## Fixed native producer

Use Rust1.100.0 compiler commit0ef1bc386059596dada8fb65b50425aab2ea637a,
target x86_64-unknown-linux-gnu. A separate ver35_definition_driver.rs source
has no caller-selected arguments, flags, source or output path. Its fixed
input is /input/definition-fixture.rs, crate ver35_definition_fixture,
edition2021, rlib metadata analysis with the same fixed sysroot/optimization/
panic-abort settings as the earlier callback probe. Stop after_analysis;
never execute fixture code. Output only /out/definitions.json.

Enumerate tcx.iter_local_def_id() after analysis. Require contiguous indices,
root0 and an earlier parent for every other definition. Read DefKind and the
basic def_key parent only: no pretty paths, names, spans or body queries.
Exhaustively map every pinned compiler DefKind variant to VER35ag's vocabulary
and payloads, with explicit refusal for Static, Macro and TestBinderConstraints.
There is no wildcard/fallback kind and no omission of unsupported definitions.
Bound4096 rows and512KiB canonical ASCII JSON, sorted keys and final LF. Build
the complete record before writing; unsupported kinds produce exit3 with the
fixed stderr `ver35 definition kind unsupported` plus LF and no artifact.
Other producer premise/write failures use a distinct fixed refusal and exit4;
compiler errors retain their compiler status. Missing callback is failure.

The record includes the existing fixed unqualified VER35ag context. Compiler
IDs are invocation-local only. The claimed commit and context are not binary
authentication; JSON structure is not proof of producer honesty. Include
implicit imports, derived implementations and non-callables. No calls,
instances, dependency effects or capability verdict is established here.

## Build and isolated application composition

Add build_definition_driver with the same explicit toolchain, metadata/support
pins, expected source SHA and optional Docker parameters as build_fixed_driver.
No source override or arbitrary compiler command. Refactor shared private
staging through a closed two-profile selector; preserve dynamic reading of
the original SOURCE constant for existing tests. New compilation case
trusted-definition-driver-build uses /input/definition-driver.rs and
/out/definition-driver, crate ver35_definition_driver. Reuse the existing
384-file/1GiB trusted-driver resource profile, source64KiB bound,234 metadata
and20 support assets, paired driver rmeta/dylib, named LLVM linker script,
command-local bootstrap, panic-unwind ABI and12MiB/8MiB transport/capture.
Add only the explicit rustc_hir metadata extern needed for typed DefKind.
The build entry never executes its native output.

The fixture application re-admits the exact in-memory native bytes using the
existing framed stream decoder and passive ELF projection. Reuse the ordinary
256-file/768MiB toolchain bundle, with full snapshot coverage and identities
matching the build's selected runtime subset. Exclude development metadata/
support inputs. Reserve native bytes and one fixed fixture before staging.
Each fixture gets an independent owned offline root, no network, read-only
inputs, unprivileged identity and bounded noexec output tmpfs. Runtime has
command-local LD_LIBRARY_PATH only; no bootstrap, arbitrary flags or native
fixture execution. Preserve existing teardown and framing checks.

Run the positive fixture first: a tuple struct deriving Debug and PartialEq,
an inherent method, a constant and a free function. Require the independent
VER35ag receiver to accept the exact output for fixed-fixture and require
finite obligations including struct/field/constructor/impl/associated_function,
free function/constant and implicit extern_crate/use rows. Derived trait and
inherent impl payloads must both be present. These are finite controls, not a
coverage proof. Then a harmless static fixture must produce the exact exit3
refusal and no inventory. A type-error fixture must retain E0308/exit1 and no
inventory. Never reinterpret another crash or missing output as a control pass.

Return only an unqualified diagnostic with exact build, driver/fixture inputs,
runtime tools/images/invocations/scripts and framed output identities/bytes.
Compare runtime tool contexts across fixtures. Keep raw diagnostics local;
they are not authenticated receipts or release evidence. F13 remains unavailable.

Acceptance: original build/probe regressions; closed new compiler/runtime
profiles and resource limits; source pin/admission and unsupported arguments;
canonical typed frame validation and malformed/wrong-state controls; staging
collision/development/context refusal; exact byte reuse; teardown failures;
real offline build and all fixed fixtures; standard-library-only Python tests,
coverage, lint, registry/docs/lessons checks and independent security review.
Installed-source composition is a later work item under #21236. Full effects,
generated capability enforcement, independent runtime observation, source/tool/
artifact/evidence/policy binding and hardware approval remain open. No registry
upload, key operation or account enrollment is introduced.
