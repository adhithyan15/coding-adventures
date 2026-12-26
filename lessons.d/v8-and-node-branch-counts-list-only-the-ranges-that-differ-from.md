---
category: Testing & coverage
---

# V8 and Node branch counts list only the ranges that differ from their parent, so a planted coverage control needs branches that go both ways

Planting an untaken block in `typescript/lz77` to show that Node's 95% branch
threshold passes it failed twice: each plant also tripped the branch threshold,
so it proved nothing. Padding the file with empty or always-true `if`s did not
help. V8 block coverage emits a range only where a count differs from the
enclosing one, and Node's `BRF` counts those ranges, not the `if`s in the source.

To keep a plant above the branch floor, add branches whose bodies run sometimes
and not always (`if (data.length > 3) { ... }`), and have the control assert
that the old gate passes before it asserts that the new one fails. A control
whose negative half is not asserted can fail for the wrong reason.
