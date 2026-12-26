### Harden the source-list check (#22617)

`code/scripts/check_source_list.py`, run by the BUILDs of state-machine,
directed-graph and cli-builder:

- reads `src/` from the filesystem instead of asking git, so a `.gitignore`,
  `.git/info/exclude` or `core.excludesFile` rule can no longer hide an orphan;
- escapes file names in its output, so a name cannot inject a GitHub Actions
  workflow command;
- fails on any symlink under `src/`;
- reports an unreadable, invalid or non-object tsconfig without a traceback;
- refuses `include`, `files` or `exclude` in any base config reached through
  `extends`, and any `extends` that is not a relative `.json` path inside the
  repository;
- accepts only plain `/`-separated paths in `files` (no backslash, `:`, `.`,
  `..` or empty segment), since tsc reads a backslash as a separator;
- reads each base config once and at most 32 configs, and cuts long values
  short in its messages;
- requires `tsconfig.json` itself to be a real file inside a repository.

The rules moved to `code/scripts/source_list_core.py`, which receives file
access and output through two narrow interfaces.
