---
category: Testing & coverage
---

# A Go overlay receipt must derive keys from the target checkout and inspect the replacement sources

During HWEB41 verification, a full HWEB29 `go test -overlay` pass was reported
from a sparse worktree. The overlay JSON used absolute `Replace` keys rooted
under that sparse HWEB40 checkout, so those keys did not identify the source
files in the full checkout used for the claimed run. The validation receipt
needed a rerun with target keys derived from the full checkout's working
directory and replacement values taken from the authoritative reviewed files.

Before reporting a full overlay pass, derive or canonicalize every replacement
key from the checkout where the test will run. Inspect the JSON to confirm each
key names the intended target file and each replacement value is the distinct,
reviewed source content meant to replace it. Then compile the affected package
and run the focused test with that overlay, recording the exact command and
result. A successful overlay command is evidence only after both sides of each
mapping resolve to the intended files.
