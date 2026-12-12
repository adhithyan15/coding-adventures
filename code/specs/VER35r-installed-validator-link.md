# VER35r — Installed codec guest validator linking

Work item: #21217. Parent: VER35o/p/q and #21161/#21172/#21189.
This diagnostic grants no authority and does not make F13 available.

Admit the exact archive/source correspondence once using the existing bounded
reader, authenticated raw Git selection and closed codec export checker. Keep
the immutable inspected member bytes, including required_capabilities.json.
Snapshot the fixed caller-pinned support inputs before any candidate tools run.
These pins remain preconditions, not source/compiler authenticity proofs.

Compile only the admitted installed library in the existing offline constrained
compiler root. Decode its bounded frame and retain the exact returned rlib
bytes. In a separate guest session, link those bytes as the wasm_leb128 extern
with the fixed trusted harness and28-role support snapshot. Never send candidate
objects or Rust metadata to host compilers, Cargo, loaders or inspection tools.

The trusted assembler stages the installed output at
/input/installed/libwasm_leb128.rlib, the harness at
/input/validator/tests/runtime_capability.rs, the artifact's declaration at
/input/validator/required_capabilities.json, the conformance library at the fixed
/input/validator/libcapability_runtime_conformance.rlib, and the other27 support
rlibs under /input/validator-libs preserving their closed basenames. Record each actual
byte identity and reject staging collisions or aggregate/file-count overflow.
All inputs are in the immutable image; only bounded noexec output is writable.

Add one private fixed compiler profile, installed-validator. Select the fixed
harness source, bin output, edition2021, aborting panic, stripped symbols,
GNU14/BFD linker flags and explicit conformance/installed extern paths. Support
library discovery uses only the staged dependency directory. No caller command,
source/flag override, Cargo build script or native host execution is accepted.
Its argv uses only fixed constants, including both explicit extern paths.
The trusted assembly records the original support role/basename alongside its
fixed staging destination. Do not interpolate input strings into the guest shell.

Measure the first diagnostic under a provisional8MiB combined decoded output
and12MiB transport ceiling for this profile only; the old512KiB/1MiB ceilings
remain unchanged for all existing profiles. Existing16MiB noexec output tmpfs,
1GiB memory, one CPU,64pids, deadline, cleared environment/proxies, capability
drop, no network/host mounts and exact owned-resource cleanup remain required.
If measured output cannot fit, refuse and revise this spec before changing the
bound. Do not silently relax older profiles or treat truncation as success.

Require exit0, empty diagnostics and output admitted by the passive ELF
projector. Retain exact returned bytes for subsequent independent outer capture
from exec. This slice links only; the separate capture entry and structural
reader retain their diagnostic meanings. A future composition must carry the
same immutable subject bytes rather than re-open a mutable path.

Tests use inert immutable data and mock only trusted tool boundaries to check
source/export refusal before tools, exact installed/support/harness/declaration
roles, closed fixed argv, bounds/profile isolation, malformed/failed output and
owned cleanup. Run a separate real installed link diagnostic without host
execution of the produced program. Independent security review before push.

Reports distinguish source/export correspondence, exact input/output identity,
unverified build receipt and not-evaluated eligibility. Static analysis,
generated interfaces, complete dependency/tool authentication, strict syscall
semantics, declared/static/observed agreement and hardware approval remain open.
Future byte persistence reuses CAS02; executor integration reuses qualified
KILN07 stage contracts. No registry publication or key/account operation.
