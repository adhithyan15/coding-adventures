---
category: Rust
---

# Adding Drop to a public Rust type breaks every consumer that moves a field out of it

### What went wrong

BR04 brick A1 (#22451) gave `dom_core::Element` a hand-written `Drop`, so that
dropping a deep tree no longer recursed once per level (CWE-674). `dom-core`
itself compiled and passed. `html-parser`, which depends on it, then failed
with six `E0509: cannot move out of type dom_core::Element, which implements
the Drop trait`, at code such as `append(…, element.attributes)` and
`body.children.into_iter()` on an owned `Element`.

A type that implements `Drop` must still be whole when its destructor runs,
so Rust forbids moving any field out of an owned value of it. That applies
to every downstream crate, not only to the crate that adds the impl.

### What to do

- Before adding `Drop` to a public type, build every crate that uses it:
  `grep -rl '<crate_name>' --include=*.rs` for direct users, then
  `cargo check -p <user> --all-targets` for each.
- Replace each move with `std::mem::take(&mut value.field)` (or
  `std::mem::replace`). The behaviour is the same, because the value is
  dropped right after.
- Put `Drop` on the narrowest type that needs it. Here it went on `Element`,
  not on the `Node` enum: with `Drop` on `Node`, every
  `match node { Node::Element(e) => … }` by value in every consumer would have
  broken too.
- Say in the type's doc comment and the changelog that fields must be taken,
  not moved.
