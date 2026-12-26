---
category: Security boundaries
---

# A check on a manifest cannot predict a package manager, so check the lockfile it will carry out

### What went wrong

A gate refused a `package.json` in which `optionalDependencies`,
`peerDependencies` or `overrides` gave a `file:` dependency another spec
(CWE-427). A review then had `npm ci` 11.13.0 install a registry package while
the check passed: `acceptDependencies` lets a registry version satisfy a
`file:` line, and npm files dependency edges under the name's NFKD form in
lower case, so `Test-Bootstrap` and `test-bootstrap` are one dependency to npm
and two to an exact-match map.

### What to do

- Check what will be installed. `npm ci` follows the lockfile: require each
  `file:` name to be exactly a link to its directory, and refuse every other
  entry under that name at any depth and in any letter case.
- The lockfile alone is not enough either: `npm ci` follows a URL spec, in the
  manifest or in a lock entry's own dependencies, when the version matches.
  Hold every non-`file:` spec to the grammar of a version range.
- Keep the manifest check as a second layer, with allow-lists for top-level
  fields and for names. A deny-list of fields misses the ones nobody read about.
- Confirm an attack and its refusal with the real package manager against a
  local fake registry (`npm ci --ignore-scripts --registry=http://127.0.0.1:...`;
  lockfile addresses on registry.npmjs.org are rewritten to it).
