---
category: Testing & coverage
---

# An integration fixture must restore shared temporary metadata before later negative cases

The D171b descriptor test temporarily added a `policy` tier to its captured
contract so a valid two-tier component list could reach the descriptor
comparison. It then ran an older negative control that expects `policy` to be
absent, without restoring the temporary contract bytes. That control correctly
became valid and failed its assertion, so the test was measuring leaked fixture
state rather than the intended negative case.

Restore the exact original temporary metadata immediately after each mutation
sequence, or isolate independent mutations under fresh uniquely named fixture
roots. Keep mutations on disposable captured fixture copies and leave the
checked-in input bytes unchanged.
