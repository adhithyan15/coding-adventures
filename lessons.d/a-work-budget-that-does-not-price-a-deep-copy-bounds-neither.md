---
category: Security boundaries
---

# A work budget that does not price a deep copy bounds neither time nor memory

The Lattice compiler got depth, work and value-size limits, and a sweep that
showed each one tripping. A security review still aborted the process with
80 KB of input: every nested block made its scope with `self.clone()`, a deep
copy of every binding above it. The copy was one line inside `child()`, so no
limit saw it. Memory was (bytes declared) x (blocks open); time was (globals)
x (loop iterations).

### The rule

Before sizing limits, grep for every `clone`, `to_string`, `to_owned` and
`format!` that expansion can reach, and ask what bounds how large and how
often each is. Share what is only read (`Arc` frames, copy-on-write), charge
what must be copied before copying it, and cap the bytes alive at once
separately from the total work: a work budget says nothing about how much of
that work is still held.
