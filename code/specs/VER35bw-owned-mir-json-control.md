# VER35bw — Owned closed native MIR JSON refusal control

#21304 continues VER35bv before broader MIR instrumentation. Add exactly one
native argument mode mir-fixture-json, using the existing fixed MIR crate,
source path and Output::Mir. A local boolean selects --error-format=json only
for this new mode; preserve every old mode's arguments/configuration/output
policy and unknown/extra-argument refusal. No caller source/path/flag is read
from arguments. Source remains bounded and independently pinned before build.

Add one private compiler runtime case typed-mir-json-type-error, fixed native
argv `/opt/rust/bin/ver35-definition-driver mir-fixture-json`, source
/input/mir-fixture.rs and ordinary MIR output path. Include it only in the
closed native-driver runtime set, reject Rust compiler generation and existing
definition-coverage capture. Keep command-local library environment, standard
framing/budgets and original nonroot/read-only/offline/tmpfs/proxy removal/
deadline/identity/cleanup. Require status1/no stdout or artifact and independently
run VER35bv's fixed structured root/direct-primary-span predicate on stderr.
Unrelated errors, raw text or misleading rendered/child/expanded spans cannot
qualify this case. Existing legacy raw-text cases remain weaker and unchanged.

`ver35_mir_json_probe.probe_mir_json_refusal` accepts only the existing trusted
toolchain, metadata/support pins, fixed producer-source digest and optional
Docker path. Own a fresh original typed-MIR fixture probe (nine frames),
re-admit its exact native ELF/projection/identity across the nested original
definition/MIR premises and retain its build/runtime context. Stage exactly
that retained native driver and VER35bv's fixed type-error bytes in one
separate new runtime root. Require its ordinary runtime tool catalog to equal
the original fixture context. Re-admit the bounded stderr and independently
return the structured predicate's data description. Complete run:10actual
frames, no package source execution or arbitrary report/native/source/command
override. Confirm cleanup after every failure path.

Report only finite owned fixed diagnostic correspondence with original lower
data-only/source-unbound/unauthenticated/unevaluated states. This control does
not authenticate compiler roots or certify effects/semantics/eligibility.
Changing native source invalidates the previous source's coverage context;
preserve old evidence and require fresh matching source/ELF/tool coverage in
the subsequent instrumentation slice. Do not inherit earlier percentages.

Tests: all prior scripts/arguments unchanged, new closed native mode/JSON
selection, exact source/native/tool/runtime staging, source/ELF/projection/
identity drift, structured root/span specificity and exit/output/teardown
refusals. Pure/inert controls, meaningful high coverage, full VER35/registry/
Ruff/docs/lessons/changelog checks, pinned rustfmt, actual10-frame isolated
native run and independent exact-head review before push. Keep detailed local
data private. No registry/key/account action or package/F13 qualification.
