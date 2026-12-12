---
category: Cross-platform & Windows BUILD_windows
---


# Win32 alarm tests must not assume CORE::alarm reports a pending timer

Strawberry Perl 5.42's `win32_alarm` can arm or cancel the Windows timer, but
returns zero rather than the previous timer's remaining seconds. The Perl fuzz
executor therefore cannot reconstruct a caller's outer deadline on that
backend, and a test that assumes `alarm 30; alarm 0` reports roughly 30 fails
even though the alarm was accepted. `Time::HiRes::alarm` may also be present as
a module while its function is unimplemented on Win32.

Probe the selected timer function rather than the module name. Use only
portable whole-second expectations when the executor falls back to
`CORE::alarm`; skip the specific caller-deadline assertions when the backend
cannot query a pending timer. Continue to test the engine's own timeout,
replacement, cancellation, re-arming, and overrun behavior with durations
rounded up past its deadline and margin.

On Win32, `CORE::alarm` is implemented with a `SetTimer` message-window timer.
A blocking `select` does not pump that window, so a test that sleeps waiting
for its own alarm can falsely report that the handler never ran. To prove
delivery, poll a short `Time::HiRes::time` deadline in ordinary Perl ops and
exit the poll as soon as the handler records that it fired. Keep that deadline
below the executor's own timeout so a broken timer still produces a bounded,
diagnostic assertion failure.
