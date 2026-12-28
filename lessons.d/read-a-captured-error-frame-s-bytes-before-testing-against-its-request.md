---
category: Testing & coverage
---

# Read a captured error frame's bytes before testing against its request id

### What went wrong

A spec said a board answers an undecodable request with an ERROR "whose
request id is 0xFFFF". A new request-id check allowed 0xFFFF, and the test
that used a captured frame failed: the frame's request id is 0. The 0xFFFF is
the `request_id` field inside the error payload.

### What to do

A frame has two request ids in an error reply, the header's and the payload's.
Say which one you mean, and write the test from captured bytes, not from the
prose. Here the header's is 0 and the payload's is 0xFFFF.
