---
category: CI & GitHub Actions
---

# A new ci.yml job placed between kiln-sandbox and d18f-message-conformance breaks the Kiln sandbox workflow test

`test_assert_kiln_sandbox_tests.py` takes the `kiln-sandbox` caller job to be
all of `ci.yml` between `  kiln-sandbox:` and `  d18f-message-conformance:`. A
new job put there adds a second `uses:` and four tests fail with "Kiln must call
its one in-repository reusable workflow". Put the new job before the comment
block above `kiln-sandbox` instead. After any `ci.yml` edit, run every test in
`code/scripts/tests` that reads the workflow, not only the gate registry test.
