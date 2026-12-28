# Go HashMap ownership and nil compatibility audit

This profile records existing observable contracts for the built-in map
adapter, separate chaining, open addressing (OA), and opt-in concurrent
wrapper. The audit does not change their public APIs. All four use exact
byte-content key identity: nil and non-nil empty `[]byte` denote the same
key. That identity does **not** promise an identical nil/non-nil slice shape
when keys are later enumerated.

| Operation on nil receiver | Adapter | Chaining | OA | Concurrent wrapper |
| --- | --- | --- | --- | --- |
| `Set` | panics | panics | returns `ErrNilMap` | panics |
| `Clear` | panics | panics | no-op | panics |
| `Get` / `Has` / `Delete` / `Size` | empty result | empty result | empty result | empty result |
| `Keys` / `Entries` / `Iterator` | empty snapshot/cursor | empty snapshot/cursor | empty snapshot/cursor | empty snapshot/cursor |
| `Clone` | new empty map | new empty map | new empty map | new empty map with distinct lock |

A non-nil zero-value map supports reads without initialization. `Set` and
`Clear` initialize it; chaining and OA allocate their default bucket/slot
capacity on first such mutation. OA's `Set` returns an error and may also
return `ErrTableFull` for a distinct insert at its configured capacity limit.
The other three `Set` methods return no value. These differences are
intentional compatibility constraints, not a common error interface.

| Boundary | Existing ownership contract |
| --- | --- |
| `Set` input key | Copies bytes on distinct insertion. Later caller mutation cannot change the stored key. Adapter also replaces its stored key allocation on overwrite; chaining and OA retain the stored key and replace only V. Byte-key identity is unchanged. |
| `Get` / `Has` input key | Read only for the duration of the call; no key is returned or retained. `Get` returns a shallow V copy. |
| `Keys` / `Entries` | Sorted by raw byte order; returned key bytes are detached from map storage. Values in Entries are shallow copies. |
| `Iterator` / `Next` | Captures sorted Entries once; each Next returns a new key copy and shallow V. Later map writes do not change that cursor. A cursor is exhausted permanently. |
| `Clone` | New map storage and detached key bytes; generic V is shallow. Concurrent Clone also owns a distinct lock. |

The plain adapter, chaining and OA maps do not promise concurrent use.
Concurrent wrapper methods lock internal map state, but a shared cursor's
`Next` is not synchronized and referenced V values remain caller-owned.
Callers must not mutate a key slice concurrently with an operation reading
it. Deep cloning V and a unified nil-mutation API are separate compatibility
questions; this audit makes no behavior change, SAT claim, or performance
claim.
