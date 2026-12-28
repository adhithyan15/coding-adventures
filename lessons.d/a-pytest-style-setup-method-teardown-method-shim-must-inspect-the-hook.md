---
category: Python
---

# A pytest-style setup_method/teardown_method shim must inspect the hook signature: hooks may omit the method parameter

**What went wrong.** `register_namespace` always called `setup_method(method)`, but pytest allows `def setup_method(self)` with no parameter. Ports of `intel8008-gatelevel` raised `TypeError` on every test.

**Fix.** `_call_hook` inspects the hook's signature and passes the method only when a parameter is declared. Two regression tests pin both forms.

**Do differently.** When emulating a framework convention, test each documented signature variant, not just the one in the first package you port.
