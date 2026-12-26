## Unreleased

- Test hardening (CWE-693): the no-ambient-authority check let through
  `Object.getOwnPropertyDescriptor(…, "constructor").value`, which is
  `Function`, and a namespace or bodiless function declaring a global's name.
  It now refuses reflective text, unlisted `Object` members, prototype access
  and writes to built-ins, built-ins used as values, and namespaces.
