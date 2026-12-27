---
category: Repo policy / workflow reminders
---

# doc-shard-cli checks the checkout it is installed in, not the current directory

`doc-shard-cli.js` finds the repository root from its own file location
(`dirname(fileURLToPath(import.meta.url))`), not from the working directory. On
#22582 I ran `node ../cos-next15/code/packages/typescript/human-language-data/dist/doc-shard-cli.js --check`
from the cos-next16 worktree, because cos-next16 had no built `dist/`. It exited 0,
but it had checked cos-next15's files. The branch had a changelog shard with two
top-level bullets, and CI's "Repo-wide metadata contracts" job failed with
"6 section shard(s) rebuild as 7 section(s)".

### Rule

- Run the shard check with the copy of `dist/doc-shard-cli.js` inside the checkout
  you are changing. If that checkout has no build, build it there
  (`npm ci && npm run build` in `code/packages/typescript/human-language-data`), or
  copy `dist/` and link `node_modules` in from another worktree for the run, then
  remove both.
- One shard holds exactly one top-level `- ` bullet. Add later detail as indented
  continuation lines of that bullet, or as a new shard.
- A green check you have not seen fail proves little. Rerun it against a known-bad
  copy once and confirm it fails.
