# Restorable diagnostic bytes through CAS02

ver35_evidence_store.py uses the shared public VerifiedCAS with an explicitly
supplied provider. It stores actual archive, exact diagnostic document, compiled
library, native validator and stdout/stderr/trace bytes. It introduces no object
store, repair behavior, global backend or execution authority.

    python3 -I /trusted/main/code/scripts/ver35_evidence_store.py record \
      --diagnostic /trusted/results/installed-outer-v2.json \
      --artifact /candidate/codec.crate --store-root /granted/private-objects \
      --expected-source-revision COMMIT --expected-version VERSION
    python3 -I /trusted/main/code/scripts/ver35_evidence_store.py restore \
      --root-sha256 ROOT --root-length LENGTH --store-root /granted/private-objects \
      --expected-source-revision COMMIT --expected-version VERSION
    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_evidence_store.py

The caller creates and grants the private existing root. The application binds
CAS02 FileBackend with a16MiB object ceiling and an explicit SHA-256 provider.
Memory/file-like providers use the same API with the same trusted bound
contract. Importing reusable code selects no native adapter. Isolated CLI
startup loads only the fixed trusted-monorepo CAS source, not candidate imports.

Recording verifies expected context, actual archive identity, canonical bounded
compiler/native/capture streams and cross-stage roles. It recomputes trace
framing and independent startup/filter data consistency from the actual trace.
This storage boundary records source/export admission rather than re-running
Git/source qualification or authenticating the observer/build/runtime origins.

Every object is inserted without replacement and independently read/verified.
The canonical bounded root index binds the exact seven roles, context and fixed
unqualified states; it is stored last. Failures may leave unreferenced objects
but return no successful root reference. Cold restore checks root/schema/types/
role budgets before object reads, verifies every returned byte, then recomputes
the same cross-stage consistency. Corruption is a failure, never a cache hit or
repair prompt. Returned in-process assets and index bytes are immutable; CLI
output is metadata only. Floating/nonfinite numeric forms are unsupported.

The real installed diagnostic persisted and cold-restored seven objects totaling
about13.5MiB. Identity does not grant approval: eligibility/capability remain
not-evaluated, receipt not-authenticated and closure diagnostic-objects-only.
Complete source/tool/support closure, provider/source authenticity, CAS02's
manual generated-interface gap and namespace/durability assumptions, KILN07
action bindings, full static analysis, Warrant and hardware approval remain open.
F13 stays unavailable. See VER35v and #21224.
