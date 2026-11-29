# HWEB22 verification runners

These isolated checks exercise the HWEB06 Go parser without changing its
runtime, package tests, or dependencies. Run them from the Go package directory
after the parser source is committed at `HEAD`:

```sh
cd code/packages/go/historical-web
GOTOOLCHAIN=local HWEB_GO=/workspace/.coding-adventures-tools/go/bin/go \
  /workspace/.coding-adventures-tools/venv/bin/python verification/parity_html2_go.py
GOTOOLCHAIN=local HWEB_GO=/workspace/.coding-adventures-tools/go/bin/go \
  /workspace/.coding-adventures-tools/venv/bin/python verification/sat_html2_go_transitions.py
```

`parity_html2_go.py` compares the public Go API against the Python reference
and a separate scanner/state oracle. Its corpus includes every shared HWEB06
vector, the HWEB00 comparison example, all 19,531 marker histories through
length six, and 2,048 seeded valid-UTF-8 markup inputs. It checks complete
trees, acceptance, error kind, and original UTF-8 byte offset.

`sat_html2_go_transitions.py` copies the exact committed Go parser sources into
a temporary same-package Go test, calls the private transition helper for all
15 mode/event pairs, and exhaustively rejects all 65,521 out-of-domain uint8
pairs. It compares the observed table with an independent HWEB06 table, then
builds bounded SAT queries from those observations with the repository Go
CDCL bridge. The state checks and the bounded tag-width arithmetic controls
apply only to the finite models described in the output; the parity replay is
the separate evidence for the complete public parser behavior.

The Python runner needs only the repository's pinned Python and Go binaries.
The temporary probe uses standard-library Go packages, and SAT uses the
existing `code/packages/python/historical-web/verification/go_sat` bridge.
