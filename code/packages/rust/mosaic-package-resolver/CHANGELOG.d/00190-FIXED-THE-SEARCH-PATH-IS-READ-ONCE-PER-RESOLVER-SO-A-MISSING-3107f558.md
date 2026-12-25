### Fixed — the search path is read once per resolver, so a missing package costs a lookup (#22355)

Every package lookup listed every search root and stat'ed every entry.
Successful lookups were cached; misses were not, and a manifest's
dependency check makes one lookup per declared dependency. A manifest
declaring 15,000 missing dependencies took 0.46 s with 10 packages on the
path, 4.7 s with 200 and 34 s with 1,000 (debug), outside every budget
limit (MEDIUM, CWE-400/CWE-1050).

- On the first lookup the search path is read into a `SearchIndex`:
  package name → directory, the first in search-path order winning as
  before, plus the first manifest refused unread (still reported when a
  wanted package is missing, as "no other package on the search path
  is `P`"). Every later lookup, hit or miss, is a hash lookup.
- The per-name `located` cache is gone; the index replaces it.
- One resolver sees one consistent set of packages. A package added
  during its lifetime is seen by the next resolver; failed loads were
  already cached per component, so this pins existing behaviour.

Not closed (INFO, CWE-367): `read_bounded` stats then opens, and
`verify_inside_package` canonicalises then opens. A file swapped in
between, in a writable package directory, is still read within the byte
cap, or blocks the open if it becomes a FIFO. Static package files are
not affected; closing it needs a non-blocking open, which std does not
offer portably.

Tests: `tests/search_index.rs` times 15,000 missing dependencies with 200
packages against 10 (at most 3× plus 0.3 s; before: 18×), and pins the
index's semantics: an earlier root shadows a later one, a package is
found by its manifest's name, the path is read once per resolver, and the
first refused manifest is the one reported. Mutants: 4, all killed (the
index rebuilt per lookup, the last package of a name winning, a refused
manifest dropped, the last refused one kept). The last survived the
first run, so the two-root refused test was added for it.
