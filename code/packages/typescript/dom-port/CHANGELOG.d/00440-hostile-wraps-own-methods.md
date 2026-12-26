## Unreleased

- Security (CWE-1321): `createHostileDom` read the inner port's sub-ports and
  methods through the prototype chain, so one that was missing could be filled
  from a polluted prototype. Only own properties are now wrapped.
