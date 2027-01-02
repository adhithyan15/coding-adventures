---
category: Testing & coverage
---

# Count quoted source bytes before assigning independent syntax fixture ranges

The first draft of a Rosie R0a punctuation fixture gave the nine-byte literal
body a ten-byte quoted interval. It needs eleven source bytes: both delimiter
quotes count. This was caught during source review before running the test.

Expected ranges must remain independent of the frontend under test, but
independence does not excuse a miscount. Count the exact source spelling,
including both quotes and every escape byte, before committing the fixture.
Decoded value length is a different quantity. Keep one test that checks the
original quoted range and a separate assertion about the decoded data.
