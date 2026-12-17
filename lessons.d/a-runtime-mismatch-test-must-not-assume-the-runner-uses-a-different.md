---
category: Testing & coverage
---

# A runtime mismatch test must not assume the runner uses a different interpreter

An installed-runtime test used `sys.executable` as the selected executable,
then unconditionally asserted that its observed version differed from the
profile pin. That test failed before checking the controller when CI itself
used the pinned interpreter. The controller was not the failing component;
the regression test had assumed a different runner runtime.

Use an independent direct probe of the selected executable to choose the
expected path. A matching runtime should pass the positive binding check; a
real different runtime should be refused, and an explicitly mismatched
reported label should remain a negative control. Run both actual runtimes when
available. Do not fake a matching version in a fixture or skip the positive
case when the runner matches the pin.
