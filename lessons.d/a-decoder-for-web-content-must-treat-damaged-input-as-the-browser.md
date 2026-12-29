---
category: QR / format-marker / file-format specifics
---

# A decoder for web content must treat damaged input as the browser's library does

Hardening the Venture JPEG decoder first turned every truncated, padded or
slightly odd file into an error. Those files render in browsers, so for a
browser that is a bug just as silent wrong pixels are. Keep the limits and typed
errors, but follow the reference library (libjpeg-turbo for JPEG) on
recoverable damage: decode what it only warns about, report the damage through a
separate entry point, refuse what it refuses. Check each rejected case against
the reference decoder on a crafted file before deciding, and compare the two
decoders on thousands of mutated files; reasoning from the specification gets
many cases wrong.
