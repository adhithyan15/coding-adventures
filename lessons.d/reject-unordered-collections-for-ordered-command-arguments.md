---
category: Security boundaries
---

# Reject unordered collections for ordered command arguments

KILN09's bounded context snapshot initially accepted any iterable, including
sets, for compiler argv and the ordered target tuple. Freezing a set's current
iteration order does not make the supplied value an ordered command: argument
positions and repeated flags can change compiler behavior.

Reject sets and frozensets at admission wherever the contract requires ordered
arguments. Preserve the supplied order of bounded lists, tuples and ordered
iterables; never sort command arguments to make an unordered input acceptable.
The existing malformed argv/target tests now exercise both unordered forms.
