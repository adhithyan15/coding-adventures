---
category: Testing & coverage
---

# A non-blocking server's single poll right after connect may answer Idle, so tests must wait for Accepted

`board-vm-tcp-server` tests connected a client, called `poll()` once and
required `Accepted`. On macOS, 100 of 100 parallel runs failed. `connect`
returning says the client has its SYN-ACK, not that the listener's accept queue
holds the connection yet; a non-blocking `accept` may answer `WouldBlock`, which
the server correctly reports as `Idle`.

Nothing promises a one-poll accept, so the test was wrong, not the server. Wait
for the first non-idle poll with a deadline. Before changing product code for a
flaky test, ask whether the asserted timing is a contract anywhere. A test that
passes alone and fails in parallel is often leaning on timing like this.
