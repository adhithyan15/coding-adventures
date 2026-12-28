## A filling run and a regrouping no longer hide a split

- The filling-run exemption now applies only where the list can hold at most
  two items (`X, optional (S, X)`, a DNS label). Before, any list with such a
  run compiled although it split two ways, such as `digit, any number of
  (between 0 and 3 of (digit or ","), digit)` (CWE-436, CWE-20).
- A hand-written list is judged whatever element its repeated body starts at,
  where it has no terminator; and where whole copies of the body stand on one
  side of the repetition, every cut is also judged with the item at the other
  end. `"a", ",", ",", any number of ("a", ",", ",")` is now refused like the
  other ways of writing the same language.
- **More is refused.** Lists written wholly in copies of the body, or after a
  literal that ends their separator, are refused more often although they split
  one way (SAFEX20 §7.5 has the rates). Writing them with `separated by` avoids
  this.
- Still accepted: a terminated or led list whose repeated body begins inside
  the item or the separator (SAFEX20 §7.5, "Not recognized").
- The list check charges the filling test for every range against every range.
- New tests: a brute-force law over every writing of small lists, and a
  manifest of the copied `safex-std` modules.
