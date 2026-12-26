### CI-S21: the warehouse pattern for CI contention

- New spec `code/specs/CI-S21-warehouse-pattern.md`: keep PR-ready work on local
  branches and push it, oldest base first, when the CI queue has room.
- New read-only gauge `code/scripts/ci_queue_gate.py` with portfolio check
  `ci-queue-gate`.
