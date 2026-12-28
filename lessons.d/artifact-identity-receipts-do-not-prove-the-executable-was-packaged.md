---
category: Testing & coverage
---

# Artifact identity receipts do not prove the executable was packaged

The first hybrid archive description said that captured ADJ executables and
standalone download ZIPs were inside it. Reviewing the full archive showed only
identity/download receipts plus frozen Python runtime ZIPs: those external
binaries and downloads had never been Git payloads. Preserve the originals in
the research workspace, list archive members before describing its contents,
and distinguish identity provenance from a self-contained replay package.
The historical archive digest and every source payload remain unchanged.
