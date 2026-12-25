# Closed core/alloc import snapshot policy

`ver35_core_import_policy.check_core_imports(payload)` accepts immutable
canonical bytes through the full `core-alloc-v1` extern projection receiver.
The context, inventory, declaration coverage, resolved references, table and
budgets are independently checked before applying a closed import policy.

The policy refuses loaded `std`, including aliased/unbound entries, explicit
declared `std`, unresolved bindings, duplicate loaded names and loaded names
outside `core`, `alloc`, `compiler_builtins`. It uses resolved table names rather
than alias spelling. A core/self alias called std is distinct from loading std.
There is no caller-selectable profile, allowlist or default host backend.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_core_import_policy.py

Success returns frozen counts and a projection identity with an explicitly
data-only observation. Even an invented empty snapshot can satisfy this finite
predicate. Producer origin is unauthenticated; source/dependency/semantic
completeness is not established; capability/eligibility are not evaluated.
Unprojected uses remain visible and unresolved as effects. The baseline is not
an attested dependency-hash allowlist or an allocator-effects proof.

Installed application integration and fresh locked fixtures are a separate
slice. Old data-only snapshots are not upgraded by implication. Complete source/
tool/dependency/body/effect/native-coverage/evidence/policy/owner binding remains
open. F13 stays unavailable; no package is qualified or published. See
[VER35az](../specs/VER35az-core-import-refusal-policy.md) and #21270/#21256.

[VER35ek](../specs/VER35ek-direct-extern-import-controls.md) retains the same
original alias/identity fixtures and immutable unqualified assertions, without
replacing imported host functions. Direct controls reject non-byte callback
objects and provider/parser/profile/allowlist overrides. They do not establish
cold-import, ambient-host or kernel isolation. Production policy is unchanged.
