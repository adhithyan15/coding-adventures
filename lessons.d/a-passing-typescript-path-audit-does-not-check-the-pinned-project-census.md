---
category: TypeScript / JavaScript
---

# A passing TypeScript path audit does not check the pinned project census

The Warrant TypeScript source-admission branch passed its package tests and
changelog checks. The repository metadata suite observed 552 configured
TypeScript projects while its census assertion still expected 551.

The path audit prints a measured inventory. The repository unit test compares
that inventory against pinned counts. Run
`python3 -m unittest discover -s code/scripts/tests -p test_typescript_tsconfig_portability.py`
on the projected merge tree before releasing a new TypeScript package. Measure
the project, shared configuration, inherited paths, compiler lock, and Node
provider counts. Update the assertions that the new package changes.
