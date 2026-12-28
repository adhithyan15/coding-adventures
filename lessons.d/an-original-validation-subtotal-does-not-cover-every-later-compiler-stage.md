---
category: Testing & coverage
---

# An original validation subtotal does not cover every later compiler stage

The first opaque-probe boundary test checked original subtotal B by asking the
entire Sharing::Off constructor to succeed at that limit. One original program
correctly required more work in its later independent Program::validate stage,
so the fixture failed before it exercised the new probe price.

Assert B against the original IR validator with its Direct view. Keep complete
shared and Off constructor comparisons at the new exact probe allowance, plus
one-under typed refusal and semantic/program comparisons. This preserves every
later compiler gate rather than confusing one stage subtotal with a complete
constructor acceptance guarantee. Retain the failed focused log and rerun the
corrected test; no production price or safety check needs to change.
