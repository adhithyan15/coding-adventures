---
category: Security boundaries
---

# Validate borrowed plan counts before retaining native invocation copies

The first native snapshot projector copied effective argument arrays before
the portable core enforced the 65,536-word aggregate limit. Existing BUILD
limits bounded the exposure, but this still violated the opt-in contract's
admit-before-retain rule. Independent review caught it before publication.

Project only already-bounded phase/step headers while borrowing operands,
then call the shared count/string/canonical-byte preflight before retaining
invocation copies or deriving other capture facts. Keep final full admission
checks too. A native negative control should make the oversized argv error
win over deliberately missing later facts, demonstrating the order of checks.
