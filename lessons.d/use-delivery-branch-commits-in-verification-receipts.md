---
category: Repo policy / workflow reminders
---

# Use delivery-branch commits in verification receipts

During HWEB42 integration, the authoritative delivery branch contained commit
`965b46640957b26edf720c787fcffac2083d03d8`. The full Go overlay and vet
validated its exact replacement files. Separately, an isolated scratch
projection at `177aa9cae07205427bde364f8603575c8d114a72` changed only the HWEB42
vector path and checked fixture selection. That probe selected
`python/historical-web` overall and in Linux, Darwin, and Windows overrides.
The projection commit is evidence about the isolated selector input, not a
claim that it is reachable from the delivery branch.

A verification receipt should identify the delivery-branch commit that holds
the code whose checks passed. Describe isolated projections separately by
their changed-file scope and the result they established. Do not cite a
scratch projection SHA as though it names the delivered code.
