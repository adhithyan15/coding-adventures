---
category: TypeScript / JavaScript
---

# Untrusted JSON must be validated before it is used as a TypeScript type

A JSON request parsed in a child process is still untrusted data, even when its
shape appears to match a TypeScript interface. A cast such as `raw.host as
V2BindingHost` changes only the compiler's view; it does not check keys, reject
accessors, bound nested values, or protect later reads from caller mutation.

At a runtime boundary, keep parsed data as `unknown` until the existing
closed-shape validator has checked it. For the Warrant host context,
`snapshotContext` applies the depth, node, and text limits and copies only
plain data properties. `readHost` then enforces the exact host keys and unique
string lists. Return a frozen typed projection and reuse only projections
minted by the module's private identity set; pass that value through binding
validation, subject construction, and manifest generation. Preserve the same
refusal on malformed input instead of coercing or defaulting bad fields.

Test both sides of the boundary: mutation of the original nested JSON after
normalization must not alter the projection, and an extra key or malformed
list must still be rejected. Existing accessor, proxy, and size-bound checks
remain useful because a TypeScript type alone cannot provide those guarantees.
