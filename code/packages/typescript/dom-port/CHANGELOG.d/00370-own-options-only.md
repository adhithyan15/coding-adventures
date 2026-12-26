## Unreleased

- Security (CWE-1321): `maxLog`, the budget option, event init fields, fault
  plan fields and rectangle sides were read through the prototype chain, so a
  polluted `Object.prototype` turned off the log cap, sent events out of a
  shadow root and started the geometry lie. Only own properties are read.
