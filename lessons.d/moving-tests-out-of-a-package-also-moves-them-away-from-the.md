---
category: CI & GitHub Actions
---

# Moving tests out of a package also moves them away from the release workflow and portfolio report

**What happened.** Three packages' tests moved into separate test programs.
The package BUILDs and the build tool were fine, but `publish.yml` still ran
vitest inside the package to measure release coverage, and
`portfolio_packages.py` looked for test files only inside the package.

**Fix.** Both now know the exact `<name>-test-cli` program for a TypeScript
package, with tests that run the workflow step itself against a failing program.

**Next time.** Before moving or renaming tests, grep the workflows and
`code/scripts` for who else assumes they live beside the source.
