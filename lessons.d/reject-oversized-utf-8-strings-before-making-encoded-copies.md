---
category: Cryptography & security review
---

# Reject oversized UTF-8 strings before making encoded copies

An input byte limit checked after `TextEncoder.encode()` does not bound the
allocation that happens before the check. The Mermaid renderer and cache
refresh path both compared the encoded length to 64 KiB, but first copied the
entire fence into a UTF-8 buffer. A caller could therefore force memory use
proportional to an already-oversized string before the limit took effect.

Reject strings whose UTF-16 code-unit length already exceeds the UTF-8 byte
limit before encoding: UTF-8 needs at least one byte per code unit. For strings
that pass, the maximum code-unit count bounds the encoded copy to at most three
times the byte limit; then compare the actual UTF-8 byte length so multibyte and
surrogate-pair text still obeys the exact byte cap.

Keep tests that detect encoding of an oversized string in both renderer and
refresh call paths, and test exact ASCII, multibyte, and supplementary-character
boundaries. A helper-only test does not prove every security-sensitive caller
uses the helper; exercise the public consumer paths too.
