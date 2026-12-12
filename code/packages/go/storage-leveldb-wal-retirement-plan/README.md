# Storage LevelDB WAL Retirement Plan

`Compose` creates a pure eligibility plan from one owner's post-flush snapshot.
It separates exact captured WAL identities into `Retire` and `Keep`, preserving
ascending order and the basename spelling observed by the sealing input. The
committed manifest's `LogNumber` and `PrevLogNumber` select files that must stay
available for recovery. A captured active WAL is inconsistent input.

The input's metadata acknowledgment, in-memory installation, scalar counters,
active WAL, retirement list, and sequence cutoff are claims from the same
serialized database owner. The package cannot attest those claims or inspect the
namespace. A future effect boundary must recheck the planned names under the
same database lease. This package performs no filesystem operations and does
not delete files.

Run checks with `sh BUILD` or `sh BUILD_windows`. The maintained model and
mutation checks are:

```sh
go test -run=^$ -fuzz=FuzzComposeRetirementPartition -fuzztime=100000x -parallel=1
python3 tools/check_mutations.py
```
