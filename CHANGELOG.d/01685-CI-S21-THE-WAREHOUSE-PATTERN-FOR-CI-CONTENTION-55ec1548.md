### CI-S21: the warehouse pattern for CI contention

- New spec `code/specs/CI-S21-warehouse-pattern.md`: push reviewed branches
  without a PR, and open PRs, oldest base first, when the CI queue has room.
- New read-only gauge `code/scripts/ci_queue_gate.py` with portfolio check
  `ci-queue-gate`.
- New portfolio check `ci-push-triggers`: no workflow may run on a non-main
  branch push.
