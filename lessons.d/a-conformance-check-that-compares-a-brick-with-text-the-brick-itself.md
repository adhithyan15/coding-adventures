---
category: Testing & coverage
---

# A conformance check that compares a brick with text the brick itself supplies passes anything: read the independent artifact from disk

Brick-kit K3's first `conform` took the model files from `BrickProof::model_files()`, and `prove` fed the same text into the claim, so the spec-digest check compared the brick with itself: a brick listing `pub fn unrelated() {}` passed. Likewise a sabotage counted as "rejected" on *any* `Err`, so a `prove` answering "not implemented" passed row 5. Two independent reviews found both.

The fix: read the model from `brick-models/src/models/` on disk and require byte equality; count a sabotage rejected only on the engine's own counterexample, per parameter set, with any other error a separate named reason.

Next time: for every check, ask "what does this compare, and could the thing under test have supplied both sides?". A check of A against A passes by construction. Write the test that plants exactly that counterexample, and revert the fix to see it fail.
