---
category: Testing & coverage
---

# A helper mock can shadow the failure injection around its caller

The first nineteen-peer coverage test injected a builder exception around
`run_probe`, but that helper installed its own successful builder mock inside
the outer patch. The negative assertion failed because the intended failing
collaborator was never reached. Call the application directly with explicit
production/builder patches for this failure case, or let the helper accept
the injected collaborator behavior. Inspect nested patch lifetimes before
interpreting a negative test as evidence of error propagation.
