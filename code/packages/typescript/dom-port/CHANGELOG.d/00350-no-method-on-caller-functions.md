## Unreleased

- Security (CWE-20, CWE-94): `components.define` bound each hook with the
  hook's own `bind`, which the caller controls: it could return a
  non-function or a different function. Hooks are now called with a
  `Reflect.apply` taken at module load.
