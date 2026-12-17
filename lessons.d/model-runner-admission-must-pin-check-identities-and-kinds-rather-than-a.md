---
category: Testing & coverage
---

# Model runner admission must pin check identities and kinds rather than a passing result count

NN59's Warrant runner accepted nineteen passing results. An actual regression
renamed an example or downgraded a claim to an example while keeping nineteen
results, and the CLI still exited successfully. Total counts did not preserve
the admitted checks or sampled claim obligations.

Pin the result identities, example/claim kinds and strict success verdicts.
Keep the seed and sample budget explicit and test their actual evaluator call.
A negative control must fail its named independent semantic oracle; an unrelated
failure, parser exception or malformed verdict cannot substitute for it.
Exercise the real CLI and evaluator with both genuine model edits and narrowly
forwarded malformed-result controls, retaining the actual failing run before
the fix. This qualifies admission of that model suite, not source equivalence.
