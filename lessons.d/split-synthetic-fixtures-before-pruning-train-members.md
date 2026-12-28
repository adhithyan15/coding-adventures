---
category: Testing & coverage
---

# Split synthetic fixtures before pruning train members

The synthetic task splitter validates the complete fixed five-series set. Calling
it again after retaining only the three training fixtures fails at setup even
though those three rows have valid train assignments. Run the canonical split
on all five exact fixtures, then carry the returned p00-p02 assignments along
when pruning validation and test members.
