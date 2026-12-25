---
category: Security boundaries
---

# A copied ownership model must not separate its cursor from shared records

A Go value copy of a model with a map and a scalar high-water mark aliases the
map but copies the cursor. The stale copy can then admit an ID again and
replace a cleanup tombstone that another copy recorded.

Keep mutable records and the cursor they protect in one shared private state
object, or make copying impossible and enforce that contract. Add a regression
that copies before the first transition, acknowledges a record through one
copy, and tries to reuse its ID through the other.
