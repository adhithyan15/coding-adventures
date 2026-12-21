### D21i — Bind generated guard contexts without mint imports

Propose a pure generated per-instance context and fixed guard, with exactly-once
issuer-authorized registration of one fresh sealed pair inside the existing
registry. Refine D21f's expected-binding linkage to avoid a privileged program
module import in the library while preserving private identity, independent
instances, no replay/rebind, F8 and unchanged v1 read/close/budget semantics.
Require exact API/generator contracts, actual context/registry duplicate-copy
controls and independent source/import/effect/origin checks before activation.
No current code, schema/catalog/type output, grant, enforcement or qualification
changes. Work item #22042; design only.
