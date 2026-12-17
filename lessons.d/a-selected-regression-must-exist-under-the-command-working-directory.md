---
category: Testing & coverage
---

# A selected regression must exist under the command working directory

A first NN59 missing-API command wrote a repository-relative test path while its
working directory was already the package. No test file was created, and
unittest exited5 after discovering zero tests. That is setup evidence, never a
missing-API regression. Use the selected cwd's actual relative test path, verify
it exists, then retain the intended ImportError and selected test module.

A separate positive new-unit failure came from reusing lifecycle's128-byte
string/depth6 JSON profile for a measured2905-byte literal CLI context and nested
observations. The old parser upheld its contract. Commit a specifically bounded
new-unit profile before implementation, retain the positive-contract failure,
and leave old parser limits unchanged. Test-controller temporary roots also
must outlive unittest cleanup until the exact selected files have been captured;
those lifetime failures are controller setup diagnostics, not semantic mutants.
