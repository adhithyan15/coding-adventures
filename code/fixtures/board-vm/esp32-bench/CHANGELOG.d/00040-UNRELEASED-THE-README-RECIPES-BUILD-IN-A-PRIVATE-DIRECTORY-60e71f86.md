## Unreleased — the README recipes build in a private directory

- Security review (LOW): the sanitizer recipe built and ran `make` in
  predictable `/tmp` paths, where another local user could plant a Makefile,
  and went on after a failed setup. Every README recipe now works under
  `mktemp -d`, and the sanitizer build runs only if its tree was set up.
