---
category: Testing & coverage
---

# A synthetic verifier fixture must pass the gates before its target guard

When a test intends to exercise a specific `check --full` or verify refusal, construct an eligible
synthetic record first, then introduce only the defect for that assertion. A committed historical
fixture may now fail an earlier provenance gate and silently stop testing the intended guard. Keep
separate controls for the historical-provenance refusal and the downstream tree or plan guard.
