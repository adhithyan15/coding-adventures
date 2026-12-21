---
category: Testing & coverage
---

# A fuzz oracle must classify every early refusal before validating receipts

A lifecycle fuzz model added a zero-value lease case to the expected refusal branch but omitted it from the later empty-receipt return. The implementation correctly refused before acquiring or closing resources; the oracle then incorrectly expected an acquired lease receipt. Keep the model's precondition classification in one place and use the same classification for error, callback-count, and receipt expectations whenever a new refusal case is added.
