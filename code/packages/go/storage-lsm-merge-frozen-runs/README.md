# Storage LSM Frozen-Run Merge

This package merges up to 64 immutable, versioned memtable runs in canonical internal-key order. The supplied run slice is ordered newest to oldest. A cursor retains one owned head per nonempty run and advances matching exact internal-key copies together, so the newest listed value wins that exact tie. Different versions and deletion markers remain in the output.

The API is `NewCursor(runs)` followed by repeated calls to `Next()`. The cursor does not materialize the union. Returned keys and values are detached. Each cursor has one owner. Separate cursors can read the same immutable runs concurrently. Persistence, range tombstones and snapshot-retention policy are handled by other layers.
