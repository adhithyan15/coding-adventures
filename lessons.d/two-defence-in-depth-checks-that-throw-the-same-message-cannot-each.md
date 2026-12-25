---
category: Testing & coverage
---

# Two defence-in-depth checks that throw the same message cannot each have a negative control

A defence-in-depth check is only shown to work if removing it turns a test
red. In lz77 the decoder has three guards over its output buffer (the
allocator's size, the room for each copy, the final position). Folding two of
their errors into one message left the suite green with the allocator-size
guard deleted: a later guard refused the same wrong buffer with the same words.

Give each guard its own message (or another observable, such as "no work was
done before the refusal"), assert it in the test, and re-run every existing
negative control after changing any error, not only the ones for the new code.
