### Fixed — a mount costs its props and the defaults its layout reads, not its callee's whole interface (#22374)

A mount was charged its callee's layout, but it also did work in
proportion to the callee's *interface*, which the layout need not
mention at all:

- it copied every default binding;
- it matched each call-site prop against the whole slot list;
- it walked every slot looking for `one-of` values.

The scope check and the hygiene rename cloned each mounted component's
slot list out of the interface cache, and scanned it for every bare word
at a call site. 38,000 defaulted slots and a one-node layout, mounted
99,000 times, took 505 s (MEDIUM, CWE-407/CWE-1050).

- Each component's interface is read once into a shared `Interface`
  record: its slots, plus each `one-of` slot's values as a set and its
  position. The cache hands out an `Arc`, so a layout that mounts the
  component no longer copies the slot list. Checking whether a bare word
  is a `one-of` value is a lookup.
- A loaded component keeps the set of names a call site may bind (its
  slots and emits), so a mount filters its props by lookup.
- It keeps the defaults only of slots whose kebab or camelCase name its
  layout contains (`mentioned_names`). Binding looks up nothing else, so
  the bindings are the same.
- `one_of_literals` visits only the `one-of` slots the call-site props
  bind, in declaration order. A `one-of` slot cannot have a default.

A mount now costs O(its call-site props + the defaults its layout reads),
and the defaults are bounded by the layout, which bytes already charge.

Tests: `tests/mount_cost.rs`.
- Three timing tests compare what extra call sites cost against a
  20,000- or 35,000-slot interface with what they cost against a
  one-slot interface. On the old code these cost 11.7 s against 0.14 s,
  55 s against 3.9 s, and 14 s against 3.2 s; they now cost about the
  same. Each side is the fastest of three alternating rounds: a single
  sample of each failed on correct code on a loaded Windows runner
  (3.77 s against a 1.87 s bound, where an idle machine measures
  55 ms). Against the old code all three still fail by 3× or more.
- Three equivalence tests pin the old output: every default the layout
  reads (by either spelling) bound, a call-site binding beating a
  default, and a string outside the `one-of` values staying a string.

Mutants: 13, all killed by deterministic tests. Three cases were added
after a first run: a default read only by its camelCase name, a string
outside a `one-of` slot's values, and the shortcut in the defaults filter
removed, since its survivor was equivalent.
