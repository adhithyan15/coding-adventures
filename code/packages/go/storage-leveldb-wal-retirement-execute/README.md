# Storage LevelDB WAL Retirement Execute

`Execute` composes a caller-attested post-commit input with the pure WAL
retirement planner before invoking any callback. It removes only the planner's
exact captured names and preserves their ascending order. The caller must hold
the same database lease and serialize the database namespace across execution
and retries.

A successful `RemoveWAL` callback is recorded as removed, while any error
matching `fs.ErrNotExist` is recorded as absent. A different removal error is
returned unchanged, recorded as uncertain, and stops the pass without a
Directory Sync. A nonempty pass that handles every name performs exactly one
Sync, including a retry where every name was already absent. A Sync error is
returned unchanged and does not claim durability; rerun the same owner-attested
input under the same lease to complete the directory barrier. Empty retirement
plans perform no callbacks and accept a nil effects value.

This package does not inspect or open paths. The supplied callbacks must be
restricted to a held database directory and the exact planned WAL basenames.

Run checks with `sh BUILD` or `sh BUILD_windows`. The named behavioral controls
are in `python3 tools/check_mutations.py`.
