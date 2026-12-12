---
category: Perl
---

# A throwing outer alarm can interrupt the test assertion that is meant to verify it

When a test verifies that an API restores a caller's alarm, do not make the
restored alarm handler `die` while the test is about to emit TAP assertions. The
alarm may expire after the API returns but before Test::More runs the assertion,
which aborts the test harness and corrupts the result. Have the handler record a
lexical flag instead, capture the operation's result, wait a bounded interval
for delivery, cancel the timer, and only then assert both outcomes.
