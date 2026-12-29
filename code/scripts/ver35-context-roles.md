# Original context-role bytes are DATA only

`ver35_context_roles.admit_context_roles` checks the exact sixteen original
payloads against a separately pinned canonical manifest. See
[VER35eu](../specs/VER35eu-context-role-data.md) and #22108/#22019/#21161.

The receiver uses existing CAS02 `Digest` and explicitly injected `HashAlgorithm`
objects and VER35 strict JSON. The application supplies import/dependency setup,
selects any existing verified CAS read ports and passes immutable owned bytes.
The core never edits its import path, opens an object store, resolves a path,
selects a native hash/backend or queries a compiler. Provider determinism/purity
and independent origin of the expected pin remain caller trust assumptions.

```
# Application composition, with CAS02 and code/scripts already importable:
from ver35_context_roles import admit_context_roles

roles = admit_context_roles(
    original_manifest, tuple(original_role_payloads),
    expected_manifest=independent_expected_digest,
    algorithm=explicit_cas02_sha256_algorithm,
)
assert roles.describe()["eligibility"] == "not-evaluated"
```

Manifest1..16384 bytes, depth4/nodes512; exactly16 ordered opaque roles, each
1..65536 bytes and total<=524288. All shape/length/native-type/canonical checks
precede any injected hash call. SHA256 identity matches require every full
preimage. Equal payloads may occupy distinct roles; this establishes no semantic
relationship between roles. The deliberately small inert profile refuses a
real SDK/archive that does not fit; it cannot truncate/split a distribution or
claim a full installation inventory. Production and instrumented context/product
roles stay separate; invocation correspondence is not interpreted.

The result is frozen DATA with fresh summaries. Ordinary validation/provider
failures yield fixed `ContextRoleError("context role DATA refused")` without
retaining caught provider causes/context. BaseException interrupts propagate.
No Python object/type is an unforgeable certificate or sandbox.

Origin is always not-authenticated; effects and capability/eligibility are not
proved. Archive members, managed installation, source/traits/cfg/dependencies,
invocation-local correspondence, first-instruction observation and consumer
pre-entry enforcement remain unestablished. No SDK/producer/consumer verifier,
receipt/gate activation, Warrant/F8/F13/signing/enrollment/registry qualification.

Run the pure registered check from the repository root:

```
python3 -m unittest discover -s code/scripts/tests -p test_ver35_context_roles.py
```

Tests use literal contracts, real boundary values, immutable inert bytes and
explicit recording hash/CAS memory compositions. No SDK/candidate/native code
or actual private evidence is inspected or executed.
