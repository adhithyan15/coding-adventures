---
category: Lua
---

# Indexed stack scope closure must pop the matching slot inclusively

When a nearest-open index points to a stack slot that should be closed, pop
while the stack length is greater than or equal to that slot. A strict `>`
leaves the matching element open and nests the replacement element under it.
The regression surfaced in omitted `LI` handling: the second list item must be
a sibling of the first inside the list container.
