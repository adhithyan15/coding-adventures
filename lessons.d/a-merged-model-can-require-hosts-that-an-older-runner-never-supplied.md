---
category: Testing & coverage
---

# A merged model can require hosts that an older runner never supplied

The NN60 runner originally evaluated embedding and normalization with an empty
host map. After promotion onto the merged NN54 embedding model, all seven
embedding checks failed with unknown lookup/scatter operations. This is an
integration error, not evidence that a deliberate mutant was rejected.

Preserve the stronger merged model and its independent hosted validator. Let the
normalization runner own only its twelve results, and qualify both validators
separately. A path selector matching both models does not mean one validator
executes both; CI adoption must run each admitted suite.
