# DB-E198 — Release Go exclusive intervals and register histories

Publish the device gate and the two history packages used by the concurrent
storage tests. The gate serializes device operations, installs restarted views,
and closes admission after a write or barrier reports an uncertain effect.
The history code derives predecessors from completed calls and searches bounded
register histories for a legal sequential order.
[Exclusive intervals](DB14c3a-go-exclusive-device-interval.md) ·
[Device replacement](DB14c3a1-go-replace-device-under-exclusive-gate.md) ·
[History order](DB14d1-go-client-history-order.md) ·
[Register checker](DB14d2-go-register-history-checker.md)

| Package | Reviewed source | Checks to repeat |
|---|---|---|
| `storage-exclusive-device` | `07040019eb9` | Exclusive admission, view replacement, write and barrier effect fencing, and timed media recovery |
| `storage-client-history-order` | `31f853c6853` | Real-time precedence, overlapping intervals, invalid histories, and independent order checks |
| `storage-register-history` | `fe228713e63` | Bounded search, replayable witnesses, impossible histories, and an independent exhaustive checker |

Compose these scopes after DB-E197. Verify both native command lists, race,
vet, offline module closure, Linux/386 execution and Windows compilation.
Repeat the guided targets and named mutation controls. Confirm that the
dependency graph adds exactly these three packages and that the repository
metadata checks pass. Confirm native CI selected each package before merging.
Publish the WAL session and its recovery specifications in DB-E209 after the
banked WAL dispatch is available.
