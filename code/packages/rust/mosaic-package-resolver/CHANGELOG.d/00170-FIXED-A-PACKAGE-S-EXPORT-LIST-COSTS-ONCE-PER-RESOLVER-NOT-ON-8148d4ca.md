### Fixed — a package's export list costs once per resolver, not once per mount (#22353)

Every mount asked whether a tag names one of its package's exports, to
qualify a bare local reference, and copied the whole export list to ask.
A manifest may list about 20,000 short names under its 256 KiB cap, so
both the copy and the linear scan at every node scaled with that list
(MEDIUM, CWE-1050/CWE-400). 10,000 mounts of an empty component took 176×
as long with 20,000 exports as with none, inside every budget limit.

- Each package's exports are built once per resolver into a shared set
  (`Arc<HashSet<String>>`, cached by package name) and every membership
  check uses it: qualifying local references, the binding check's call
  targets, the nested-interface walk and the export check on load.
- The other half of #22353, every mount paying for its whole callee
  before dead branches fold away, was closed by the byte budget (#22352):
  each mount is charged its callee's size before it is copied.

Tests: `tests/exports.rs` times two shapes, 10,000 mounts and one
layout of 20,000 local references, against a one-export baseline; 20,000
exports may cost at most 4× plus 0.5 s (before: 176×). Mutants: 4, all killed (a
linear scan when qualifying references, the set rebuilt per mount, the
list copied per mount, a linear scan in the binding check). The first
run left the binding-check scan alive, because that walk visits each
layout once and a 100-node layout was too small to show it; the wide
shape was added for it.
