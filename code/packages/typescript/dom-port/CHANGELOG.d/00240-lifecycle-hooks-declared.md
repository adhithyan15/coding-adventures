## Unreleased

- Security (CWE-1321, CWE-665): `components.define` copied the lifecycle with a
  spread. That dropped a class instance's methods, and the copy inherited hooks
  written to `Object.prototype`, which the port then called. Hooks are now read
  once from the object or its class chain, never from the last prototype, and
  are called with the lifecycle object as `this`.
