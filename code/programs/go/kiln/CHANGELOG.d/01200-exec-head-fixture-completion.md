# Exec-head race fixture completion

Replace the poller-versus-settle test's short-lived terminal `/bin/true` copy
with a probe that waits on an invocation-owned FIFO. The harness observes its
actual sidecar record, checks the live executable identity, and releases it.
The probe independently reports identity and completion. Retain existing
status assertions and add exact per-process pairing, ordering and head checks.

Add subprocess tests for liveness at the gate, identity, correct completion,
wrong tokens and EOF, plus count/order/identity negative controls and tests of
the sidecar observer. Production supervisor, sandbox, classifier, selectors
and timeouts are unchanged.
