---
category: Cross-platform & Windows BUILD_windows
---

# A Windows unittest glob must use cmd-compatible quotes or it can discover zero tests

The scalar-affine program had only a shared POSIX `BUILD` line:

```sh
PYTHONPATH=src:../../../../code/packages/python/neural-graph-vm/src:../../../../code/packages/python/neural-network/src:../../../../code/packages/python/multi-directed-graph/src python3 -m unittest discover -s tests -p 'test_*.py'
```

On the Windows runner, the Go build tool launches each line with `cmd /C`.
`cmd` does not treat single quotes as quotes, so Python received the pattern
`'test_*.py'` including the quote characters. `unittest` matched no filenames
and printed `Ran 0 tests` / `NO TESTS RAN`; the package correctly failed. The
runner had installed the configured Python 3.13.17, so this was command
discovery, not a Python-version incompatibility. The shared line also used the
POSIX `:` path separator, while Windows Python needs `;`.

The package now has a separate `BUILD_windows` recipe. It sets the Windows
`PYTHONPATH`, uses cmd-compatible double quotes for the glob, and uses a
nonempty test suite. The path assignment has no space before `&&`, so no
trailing space becomes part of the value. A regression exercises the build
tool's actual Windows file selection and checks the Python discovery positive
and literal-single-quote negative cases. Hosted Windows execution still comes
from Windows CI; a Linux pattern oracle does not claim native Windows pass.

Do not change the runner's pinned Python version to work around a shell quoting
error. When discovery reports zero tests, check the command as parsed by the
platform shell and use that platform's path-list separator and quotes.

# A Windows unittest glob must use cmd-compatible quotes or it can discover zero tests

TODO: what went wrong, what the fix was, and what to do differently. Replace this line.
