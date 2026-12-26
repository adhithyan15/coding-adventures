---
category: Repo policy / workflow reminders
---

# A hand-written coverage gate script in a package was replaced by the Kiln plugin Judge: put test judging in the plugin, not in per-package scripts

**What went wrong.** While moving `typescript/lz77` to a 95/95 coverage
requirement, a `tests/coverage_gate.mjs` script grew round by round (per-file
thresholds, test-name matching, source rules). It called `console`,
`process.exit`, `fs` and `spawnSync` straight from its logic, against CLAUDE.md
rules 16-19. Two security-review rounds missed that, because they looked for
ways to fool the gate, not for rule breaks. And every package would have needed
its own copy.

**Fix.** The script was removed before merge. Running and judging unit tests is
a Kiln npm-plugin action with one judge (KILN22). The package keeps only its
declared inputs (`tests/expected-tests.txt`) and a plain `node --test` command.

**Next time.** Before writing a gate script in a package, ask whether it is
build-system logic; if it is, it belongs in a Kiln plugin. Any script that stays
is reusable code: keep host calls at a thin entry behind narrow interfaces, ask
reviewers to check rules 16-19 by name, and add a source-scan test for direct
`console`, `process`, `fs` and `child_process` use.
