---
category: Testing & coverage
---

# Check the actual phase runner argument order before invoking a metadata smoke

**What went wrong.** A metadata-only invocation assumed named expected-head and
expected-exit options, but the reviewed runner accepted those values as
positional arguments. Its parser refused before creating a phase, target or
compiler command.

**What worked.** Retain the actual parser refusal as setup evidence, read the
runner's real argument declaration, then run the metadata smoke with the correct
positional order. Verify that no phase or target was created before approving a
compiler invocation.

**Do differently.** A reviewed runner does not validate an invented invocation.
Bind its exact CLI and source hash to the launch plan, use the same preflight
control path for smoke and execution, and keep parser errors separate from
product-test failures. Never count a refused setup command as a regression red.
