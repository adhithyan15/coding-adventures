# VER35an — Pure codec core/alloc construction boundary

#21250 under #21184/#21161. Narrow ambient library authority without changing
the codec's behavior or public types. Keep the monorepo and existing external
validation applications. This is a construction increment, not qualification.

## Source and compatibility

The production source currently uses std::fmt, std::error::Error, owned String/
Vec, format! and ToString. No runtime Cargo dependency or MSRV is declared.
The repository toolchain is Rust1.100.0 in mise.toml. Use unconditional
#![no_std] and #![forbid(unsafe_code)] in the library, explicit extern crate
alloc, alloc::{format,string::{String,ToString},vec::Vec}, core::fmt and
core::error::Error. Do not add a std feature/default backend or dependency.
Vec/String and Error/fmt remain the identical types/traits reexported by std,
including caller-constructible Leb128Error fields and consumer-owned formatting.
Keep version0.2.0, six public functions, private helper and observable behavior.

Trusted unit tests may explicitly link std only under cfg(test) and import
their Box/vec macro there. External runtime/Warrant integration applications
continue to use std in their own crates, excluded from the export. No unsafe
allowance or ambient std import is added to production. Forbid is a compiler
lint under the reviewed invocation; arbitrary consumer flags/modified sources
are not protected by a claim about this source attribute.

core::error::Error requires Rust1.81; the selected export's Cargo.lock v4 and
normalization also need compatible Cargo. Declare/test Rust1.83 as the new
package minimum only after fresh private archive unit/doc and std-consumer
compatibility checks pass on1.83. Retain1.100 as the qualification compiler;
MSRV smoke is not confinement/evidence qualification. No preexisting lower
MSRV commitment was found in the package contract. If1.83 compatibility cannot
be established, do not advertise it or silently widen the build profile.

Add only rust-version="1.83" to descriptive Cargo metadata. Extend VER35e's
closed data-only correspondence checker to recognize precisely the legacy
absent rust-version or exact string1.83. Propagate the independently admitted
source's choice to the expected normalized metadata; reject other values/types,
installed/source mismatch and unknown fields. Keep historical admitted legacy
exports checkable. No executable target, dependency, feature, hook or configuration
authority changes. This metadata does not prove a compiler actually used1.83.

## Independent construction controls

After new source/evidence/export correspondence is committed and admitted,
exercise the unchanged original source as a positive offline compiler premise.
Then separately append fixed harmless probes to private in-memory copies only:
an ambient std::fs reference must fail E0433; an empty unsafe block must fail
the forbid lint; a local allow(unsafe_code) override must fail E0453. Never
execute probe code or target a real file. Compiler crashes/unrelated errors,
successful compilation or output artifacts cannot satisfy negative controls.
Do not mutate the admitted archive/source paths or label probe bytes as the
original source. Record original/probe identities and exact fixture commands.
Use the existing bounded offline compiler/immutable staging/cleanup interfaces;
no arbitrary source/flags/backend selectors or limit weakening.

No_std alone cannot stop deliberate std reintroduction, dependencies, unsafe/
FFI/macro/assembly escapes or a malicious compiler. Generated narrow interfaces,
independent complete static analysis, exact build/artifact verification and
runtime enforcement remain necessary. Allocation uses the consumer/runtime's
allocator; formatting delegates to its sink. No new ambient host capability or
claim that these transitive/implicit effects are fully certified is introduced.

## Evidence, targets and acceptance

Regenerate source-bound lexical effect/Warrant manifests and report-only
ASSURANCE through their actual tools, preserving every qualification gap and
unapproved/not-live proof state. A new source hash requires new evidence, not a
manual digest edit. No behavioral Warrant claim or runtime grant is widened.
Run unit/doc/std-consumer compatibility, scoped lint/analyzer, full Warrant
evidence/controls and required locked runtime/observer checks appropriate to
the change. Check actual exported normalized metadata/source/license and pure
installed tests with pinned Cargo1.100 and minimum1.83; preserve strict archive
admission before materializing test data. Check wasm32-unknown-unknown rlib
compilation with the supported pinned toolchain if its target can be installed;
compile-only portability does not establish browser runtime/interface coverage.
Record platform/environment limitations rather than relaxing them. Full Rust
workspace compilation remains independently subject to available native system
libraries; scoped checks do not claim an unavailable workspace check passed.

Required controls cover exact optional MSRV propagation/refusal, absence of
ambient std/unsafe construction under the reviewed invocation, exported std
type/trait compatibility and unchanged behavior/evidence. Meaningful tests,
coverage/lint/docs/lessons/registry and independent security review precede
warehouse push/PR. This changes neither publication workflows nor F13's
unavailable state. Full effects, native producer coverage, complete source/
artifact/evidence/policy/generated-interface/owner closure remain open; no
registry, hardware/key/account/enrollment operation.
