### Security: the lock file names every download by content

- 2,283 entries of `package-lock.json` had a version but no `resolved` or
  `integrity`, so `npm ci` accepted whatever the registry served for them,
  the `tsx` that runs in the deploy job included. Both fields are filled in
  (and the one such entry in `diagram-ir`); no package name or version
  changed. A deploy test now requires them in every lock file the Forme sites
  install from.
