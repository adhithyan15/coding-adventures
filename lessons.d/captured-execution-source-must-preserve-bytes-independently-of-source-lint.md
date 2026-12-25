---
category: Python
---

# Captured execution source must preserve bytes independently of source lint

The full-million evidence collector retained the exact child program used for
an offline consultation. Linting it as new maintained Python source reported
E401 for its original `import json,sys`. Reformatting that file after execution
would break the report's child-source SHA and misrepresent what was measured.

Publish such captured execution text as an explicit `.py.txt` evidence payload,
preserve its bytes and digest, and lint maintained producer scripts separately.
Apply source-style checks before future executions when possible; never make a
historical execution look compliant by silently rewriting its source afterward.

The same publication check found standard CSV CRLF, Matplotlib SVG path spaces
and trailing source-table cells in captured, hash-pinned files. Preserve them
with narrowly scoped Git whitespace attributes and verify index/blob identity;
do not strip bytes to make a historical artifact pass a source-style check.
