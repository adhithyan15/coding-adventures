## Unreleased

- Security (CWE-471): exported functions were not frozen, so any holder of
  one could hang properties on it, and the hostile wrapper called a wrapped
  method through its `apply` property. Every function the package hands out is
  now frozen, and wrapped methods are called with a captured `Reflect.apply`.
