# DB14c3b1a and DB14c3b2a — Generate real concurrent storage histories

The current fixtures run real storage calls in their unit suites. Their
guided targets generate checker inputs. Extend the guided tests to exercise
the storage calls directly.
[Ready WAL fixtures](DB14c3b1-go-ready-wal-concurrent-history.md) ·
[B+ fixtures](DB14c3b2-go-bplus-concurrent-history.md)

First generate bounded Ready WAL batches through the real exclusive gate,
worker runner, pager and WAL. Keep a small, reproducible event schedule and
enforce overlapping invocation intervals with channels. Vary initial
presence, empty and arbitrary values, operation kind, worker order and the
restart boundary. Check the exact successful commit IDs and physical ranks,
the value recovered from durable media, and the linearizability witness
against an independent enumeration of admissible sequential histories.

Reuse the workload shape for B+ catalog reads and propagated updates. Compare
the durable catalog, leaf, WAL receipts, and visible value after reopening.
Keep the initial workload to a fixed single-key register. Verify at least
one timing-dependent assertion by deliberately returning a stale success
after a completed write. Verify another by removing an acknowledged commit
from the durable history.

Run the bounded guided calls with a reproducible corpus, both native recipes,
race and portability checks. Retain a separate table of timed HDD cuts at
WAL and data publication boundaries, with old and new cold images and a
second cold reopen. Report the guided integration and model cases separately
when admitting the reference for ports.
