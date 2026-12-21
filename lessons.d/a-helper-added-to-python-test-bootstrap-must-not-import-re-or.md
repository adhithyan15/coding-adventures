---
category: Python
---

# A helper added to python/test-bootstrap must not import re or recurse unguarded: the capability audit of test-bootstrap asserts zero capabilities

**What went wrong.** `testkit.py` (porting helpers for `python/test-bootstrap`) used `re.search` inside `raises(match=...)` and recursed in `Approx._close` and `MonkeyPatch.setattr`. `ca-capability-analyzer`'s `test_analyze_test_bootstrap_is_pure` asserts the bootstrap needs ZERO capabilities; the analyzer counts `import re` as the `regex:re` capability and flags unguarded direct recursion (CWE-674). The audit failed only in a different package's tests, so the porting agents hit it, not the author.

**Fix.** `raises(match=)` takes a substring (`str`) or any object with `.search` (a caller-compiled pattern), so the bootstrap never imports `re`; `Approx._close` carries a depth parameter with a bound; `MonkeyPatch` calls `builtins.getattr/setattr/delattr`.

**Do differently.** Never declare a capability or edit the audit to make it pass. After touching `test-bootstrap/src`, run `analyze_package` on it (or the ca-capability-analyzer suite) before committing.
