## Unreleased

- Security (CWE-178): `tree.byTagName` used `toLowerCase`, which also folds
  U+212A (the Kelvin sign) to `k`. It now folds ASCII letters only, as tag
  matching does elsewhere.
