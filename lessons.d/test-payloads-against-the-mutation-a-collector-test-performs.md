---
category: Testing & coverage
---

# Test payloads against the mutation a collector test performs

An incremental collector regression stored a child pointer into a parent object,
then checked that every surviving object's first byte was still zero. That check
was wrong for the parent: the tested barrier store had intentionally changed its
payload.

Check heap membership before reading payloads, then assert the expected contents
for each object's role after the test's mutations. Also check every allocation
before writing through its returned address so allocation failure cannot turn a
test into a null-pointer write.
