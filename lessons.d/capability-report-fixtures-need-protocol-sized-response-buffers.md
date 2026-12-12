---
category: Testing & coverage
---

# Capability report fixtures need protocol-sized response buffers

A generic descriptor test used a 128-byte output buffer for `CAPS_REPORT`. The
report did not fit, so the device returned an error frame and the test then
tried to decode that error payload as a capability header.

Size fixture buffers for the full protocol response, not only the header. The
existing handshake test uses a 256-byte device payload and 320-byte response;
reuse those capacities when the descriptor includes its capability list.
