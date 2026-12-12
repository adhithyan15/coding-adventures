# VER35ac — Offline fixed compiler-driver build

Work item #21233, prerequisite under VER35aa/ab. Build only a fixed trusted
candidate-free driver probe; do not implement installed semantic extraction in
this increment. The probe's main ignores process arguments and contains only a
fixed harmless compiler invocation. Its after_analysis callback can observe a
bounded contiguous set of local definition indices and emit a diagnostic count;
neither count nor compiler-success marker certifies semantic completeness.
The built probe is not executed in this build increment, including on the host.

Accept the existing trusted compiler root, VER35ab metadata pin path, separately
pinned VER35ad compiler-support assets and an
externally expected lowercase64hex SHA-256 for the fixed reviewed probe source
in the trusted tool checkout. No override source/path or caller compiler flags.
Validate expected source hash syntax and metadata policy/snapshot, then read
the fixed source through the safe reader with64KiB bound and require exact
expected bytes before host compiler/linker tools. Retain those bytes and frozen
metadata assets without re-opening after checks. The metadata snapshot remains
caller-pinned/unauthenticated. A source hash does not prove produced bytecode.

Introduce a separate trusted-driver-build resource profile384files/1GiB total,
with the existing256MiB per-file bound. Normal profiles remain256files/768MiB.
Reserve all234 metadata files,20 support assets, fixed source and a fixed LLVM
linker-script alias (256 inputs total) before compiler
and native-linker snapshots. Reuse the GNU14.2/BFD driver selection and exact
runtime/resources; enforce the selected profile during both snapshot helpers
and after final assembly. Reject unknown resource profiles, collisions and
limit violations. Only the new fixed compiler session case selects this budget.

Require trusted compiler release1.100.0, existing host/target context and exact
observed commit0ef1bc386059596dada8fb65b50425aab2ea637a in this profile.
Version output and file hashes do not authenticate the compiler's origin.
Keep tools snapshotted through the current hardened readers and fixed runtime
discovery, never candidate paths. Stage source /input/fixed-driver.rs and
metadata/support /input/compiler-metadata/FIXED_BASENAME, except pair the full
driver metadata beside the existing dylib under /opt/rust/lib. Existing driver shared object
remains /opt/rust/lib/librustc_driver-62d0ff9ea62999cc.so; explicit rustc_driver
extern set explicitly names both paired full metadata and existing runtime
using two fixed rustc_driver extern options, not an additional arbitrary library.
Rust1.100's exact-path extern set excludes search-directory alternatives: an
rmeta-only binding resolved types but refused dynamic linkage. Its pinned
parse_externs implementation merges repeated exact-path externs, and the crate
locator reads full rmeta before the dylib metadata stub. Keep the fixed runtime
dependency directory for the remaining explicitly selected lookup context.
Explicit fixed compiler metadata externs supply rustc_interface, rustc_middle
and rustc_span. The separately pinned conservative support profile includes
trusted prebuilt shared proc-macro metadata dependencies/static archives needed
for compiler dependency resolution. This does not invoke a new source proc
macro/plugin or bundled component installer. Do not expose these build inputs
or unstable feature environment to future candidate analysis. The initial
metadata-only attempt failed before producing a driver: its selected dylib
contained only a metadata stub, and compiler dependency resolution also needed
derive_where and other support metadata. VER35ad explicitly expands only the
trusted driver build TCB; do not silently widen VER35ab or ordinary profiles.

The sole new closed invocation compiles crate ver35_fixed_driver as bin with
edition2021, explicit sysroot, existing opt0/debug0/metadata settings,
but panic=unwind for this trusted tool to match the compiler library's linked
panic_unwind runtime. The real build refused the inherited panic=abort
setting; preserve panic=abort for every previous profile and future artifact
analysis context unless its own reviewed policy changes. This is a trusted
compiler-tool ABI requirement, not a candidate package grant.
Use GNU BFD/strip flags, fixed prefer-dynamic and dependency search directories. It
reads the fixed source and writes /out/fixed-driver. Enable RUSTC_BOOTSTRAP=1
only on this trusted driver-build compiler command to admit rustc_private.
The surrounding shell, other compiler cases and future candidate analysis must
not inherit that variable. Source/caller data cannot choose it or another flag.

The compiler's native metadata requests -lLLVM-23-rust-1.100.0-stable. Runtime
discovery selected only its already snapshotted libLLVM.so.23.1-rust-1.100.0-stable
file, so the first otherwise type-correct/unwind-compatible link refused that
lookup. Add only a fixed trusted INPUT linker script at
/opt/rust/lib/libLLVM-23-rust-1.100.0-stable.so referring to that exact staged
file, plus native search directory /opt/rust/lib. Require the target to be
present in the immutable tool bundle; reject aliases/collisions and record the
script identity. Do not duplicate the208MB runtime, create a host symlink or
resolve a candidate/host path. The tiny script is a trusted compiler build
input, never a package hook or alternative native runtime provenance claim.

Reuse offline nonroot/read-only/no-network/capability/host-mount confinement,
bounded noexec output,180s session/60s commands and separately bounded cleanup.
Require exit0, empty diagnostics and passive ELF64/x86_64 projection; retain
actual driver bytes. Allow only this new profile the same existing native
transport12MiB/decoded8MiB budget used by the installed validator. Old frame
limits remain unchanged. There is no native driver execution, host ldd on its
output, candidate build or package-manager operation.

Return a versioned diagnostic with fixed source identity, exact metadata
catalog/context, tools/image/invocation, raw driver output and projection.
Build receipt not-authenticated, compiler/source correspondence not-established,
eligibility/capability verdict not-evaluated. No production extractor, complete
runtime closure, typed inventory schema/receiver, effect verdict or owner
approval is implemented. Separate later work must run the fixed probe inside
its explicitly staged root, define/validate a structured inventory and perform
installed analysis, full interface/effect/dependency/dispatch closure and
independent artifact-bound evidence/policy/Warrant checks. F13 unavailable.

Controls: admission before tools; fixed source and metadata retained despite
later path drift; profile-specific count/byte bounds with normal limits intact;
compiler commit mismatch; fixed arguments and bootstrap isolation; metadata
staging collisions and actual assembly budgets; output framing/projection and
owned teardown failures; CLI context/unknown unqualified states. Real local
isolated build, clean-interpreter regressions, coverage/lint/docs/lessons and
mandatory independent security review. No registry/account/key operation.
