# Storage page lifecycle

This package reduces the state of one relative data page. `Reserve` starts a
new generation, `Link` makes that generation reachable, `Retire` records the
Ready epoch and committed WAL rank, and `MakeReusable` clears those fields only
after an outer durability layer has admitted reuse. `Validate` checks the
portable state shape independently of any transition.

The reducer is a pure state model. It does not establish page ownership, inspect
tree references, read or write media, or publish a WAL commit. The durable
allocator must combine those separate proofs before applying a transition. Run
the three commands in `BUILD` or `BUILD_windows` from this directory.
