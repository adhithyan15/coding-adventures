## Unreleased

- Security (CWE-1321): a hole in the array given to `replaceChildren` or
  `observedAttributes` was read through the prototype chain, so a polluted
  `Object.prototype[0]` supplied the element. Holes are now refused.
