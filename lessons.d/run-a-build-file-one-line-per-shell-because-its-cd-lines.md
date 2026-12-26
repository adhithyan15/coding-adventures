---
category: BUILD files & dependency management
---

# Run a BUILD file one line per shell, because its cd lines do not carry over in the build tool

Verifying dependents with `bash -e BUILD` made `cd ../x && npm ci` carry into later lines, so `npm test`
ran in another package and failed with `Missing script: "test"`. The build tool runs every BUILD
line in its own `sh -c` from the package directory; a local rerun must do the same, for example
`while read -r line; do sh -c "$line" || exit 1; done < BUILD` (skipping blanks and comments).
