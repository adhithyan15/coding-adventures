---
category: Supply chain & CI pinning
---

# A lock file entry without integrity pins a version, not the bytes npm ci will run

The products site's `package-lock.json` had 2,283 entries with a version and
nothing else. `npm ci` succeeded, `npm ci --ignore-scripts` looked locked, and
the `tsx` that runs beside the deploy job's write token was fetched unverified.
Check every non-link entry for a registry `resolved` and a `sha512-`
`integrity`. Fill gaps from the registry for the exact `name@version`, and
prove with a before/after diff that no name or version moved.

The same review replaced a search for bad install commands with a closed list
of allowed ones: npm has too many aliases (`in`, `clean-install`, `udpate`)
and too many ways to turn scripts back on to enumerate what is unsafe.
