### Added: restorable diagnostic bytes through shared CAS02

Persist seven actual archive/report/compiler/native/stream roles through the
shared verified store, with explicit provider/hash binding, strict profile/type
and byte budgets, cross-stage consistency and verified read-back. Store a
canonical unqualified root last; cold restore verifies all referenced bytes.
Corruption/missing/context/role drift refuses without repair or authorization.
The diagnostic-only profile does not claim complete authenticated release closure.
