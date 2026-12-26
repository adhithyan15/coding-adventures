---
category: Security boundaries
---

# Generated filtered input views need a disjoint reserved predicate namespace

Security review found that the compiler's generated `input__` relation names
shared their namespace with declared output predicates. A filtered view must
only be populated by its compiler-generated filtering rules. A package author
must not be able to declare that name as an output signature. Package name
concatenation also needs an unambiguous boundary so two installed assets cannot
accidentally share a derived relation.

Reserve the entire `input__` predicate prefix for compiler-generated views and
reject the `__` delimiter in package names before compiling. Predicate atoms
start with a letter, keeping the delimiter boundary unambiguous. Add pure
validation rejection tests for both naming constraints, and retain separate
tests proving that installed packages use different derived relation names.

Treat generated intermediate names as part of the typed interface's security
boundary. Apply a single naming convention to compilation and result matching;
verify its injectivity and separation from all user-declared namespaces.
