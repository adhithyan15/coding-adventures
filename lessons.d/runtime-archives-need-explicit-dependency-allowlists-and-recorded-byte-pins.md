---
category: Security boundaries
---

# Runtime archives need explicit dependency allowlists and recorded byte pins

An hours-long training helper originally swept all matching file extensions in
live runtime directories into its output ZIP. That could include an unrelated
note/config added during the run or mix runtime epochs. Review an explicit
dependency allowlist, reject symlinks, capture its bytes before waiting, and
verify archived hashes against the case's actual code pins. Package the reader
from captured CAS objects rather than rereading a mutable checkpoint path.
