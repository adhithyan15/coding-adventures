---
category: TypeScript / JavaScript
---

# A forwarding wrapper must forward option objects through a Proxy, not a copy of named fields

`directed-graph-test-kit` wraps real graphs and must replace one option (the
step `meter`) without changing how the package reads the rest. The first
version handed the package a stand-in object with a getter per named field
(`allowSelfLoops`, `limits`, `meter`). Then `directed-graph` started reading
only the caller's OWN option properties (`Object.hasOwn`, against prototype
pollution), and the stand-in quietly broke that: every field was now an own
getter, so an option the caller merely inherited was read and applied.

The fix was a `Proxy` over an empty target whose `get`, `has`, `ownKeys`,
`getOwnPropertyDescriptor` and `getPrototypeOf` traps ask the caller's object
at the moment the package asks, intercepting only `meter`. Descriptors are
reported with `configurable: true`, which is what lets a Proxy describe
properties its target lacks (and keeps frozen caller options working).

What to do differently: when one layer forwards input to another that has
its own reading rules, forward the questions, not your idea of the answers.
Put frozen, inherited and getter-based inputs into the conformance scenarios,
so a change in the inner layer's reading rules shows up as a difference.

A second, smaller trap from the same kit: a runtime check that a wrapper
covers "every method on `Graph.prototype`" also sees TypeScript-`private`
methods, which are ordinary prototype properties at run time. List those
explicitly, and let a mapped type over `keyof Graph` (public members only)
catch new public members at compile time.
