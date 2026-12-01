---
category: Rust
---

# Build writer nodes before borrowing the mutable generator again

The PIF builder's convenience methods mutate one `Writer`. Nesting a call such as
`g.app(g.var(2), &[g.var(1)])` borrows `g` mutably for the outer call while also
trying to borrow it for the arguments, which Rust rejects.

Create each variable, constant, or intermediate application in a local first,
then pass those handles to the next builder call. This also makes the de Bruijn
scope of each node easier to audit.
