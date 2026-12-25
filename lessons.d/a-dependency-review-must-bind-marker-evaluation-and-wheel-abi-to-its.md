---
category: Supply chain & CI pinning
---

# A dependency review must bind marker evaluation and wheel ABI to its qualified interpreter

The numerical CI proposal initially checked five root versions while selecting
transitive requirements and wheel tags from whichever Python launched it. The
filename still called that closure qualified Linux CPython 3.12. Review caught
the mismatch before any network/download work.

Match Python version, implementation, OS and machine to the captured experiment
before selecting dependencies. Evaluate markers against an explicit captured
environment and record selected wheel tags. Snapshot installed METADATA once
and recheck it at completion; equal version strings do not detect a changed
requirement or licence declaration. Keep published metadata and wheel metadata
for review without claiming installation-content equivalence or approval.
