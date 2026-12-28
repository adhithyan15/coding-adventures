---
category: CI & GitHub Actions
---

# Use the package drift checker in generated evidence integration tests

PR #22180 removed the panic hook from the generated GF256 harness. The
package BUILD passed because `gen_evidence --check` allows that one line
to differ during the CI-S16 migration. Both hosted build shards failed
the Warrant Grammar integration test, which compared fresh generator
output to the fixture independently.

Use the same check driver for package BUILD and integration checks of
committed harnesses. This keeps the comparisons aligned during a staged
migration and returns both entry points to strict equality when the
driver's temporary tolerance is retired. Run the generator package's
integration tests when updating a generated consumer fixture.
