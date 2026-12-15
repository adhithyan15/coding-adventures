---
category: Testing & coverage
---

# Borrowed resource adapters must not reclassify consumer exceptions

The first pinned archive adapter placed the gzip/tar consumer directly inside
the shared reader's context. That reader intentionally maps OSError/ValueError
from its consumer into a fixed CandidateError. A malformed gzip error could
therefore be relabeled as path admission instead of reaching the archive
parser's existing error mapping, despite both outcomes refusing safely.

Keep the owned pin lease in an ExitStack and close it explicitly in finally.
Do not forward the parser's original exception into that resource context.
Final pin/stamp checks and FD cleanup still run, and cleanup failures still
refuse. Test original consumer exception identity and the unchanged public
parser refusal; checking only an ARTIFACT code would miss the changed boundary.
