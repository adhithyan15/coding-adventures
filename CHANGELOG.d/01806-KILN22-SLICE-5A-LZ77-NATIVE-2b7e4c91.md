### KILN22 slice 5a: lz77 is native

- `typescript/lz77`'s ownership marker says `native`: Kiln decides, and `BUILD`
  still runs beside it and is compared.
- `publish.yml` refuses to release a package that Kiln alone builds, reading
  the marker at the released commit and on `main`.
- `npm_lockfiles.py` requires a lockfile for a marked package even when no
  `BUILD` installs it.
