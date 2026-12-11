---
category: CI & GitHub Actions
---

# A repository-wide scan must say which trees it reads, because the language corpus is most of the repository

**What went wrong.** The products site's docs generator found CLI Builder specs
with `git grep '"cli_builder_spec_version"' -- ':(glob)**/*.json'`. Of the
repository's 226,733 tracked JSON files, 217,143 (96%) are the human-language
corpus under `code/learning/human-languages`, and none of them is a CLI spec.
Cold, that grep took 24 s on Linux. On #21106's macOS run,
`human-language-data` was building the corpus on the same runner. The two
real-repository Mermaid tests took 83 s and 76 s against 60 s budgets and
failed. The same tests passed on #21087, where the corpus package was not in
the affected set.

**Fix.** Search only where specs can live: `code/programs`, `code/packages` and
`code/specs` (`SPEC_PATHSPECS`). The existing test still greps the whole
repository and requires the same count, so the narrower scope cannot drop a
spec silently. `gitRepoIo` now remembers each distinct grep, the way it
already remembered its file listing. Cold, locally: 12.4 s down to 5.3 s, and
14.3 s down to 1.1 s.

**Do differently.**
- Any tool that walks "every X file in the repo" pays for the language corpus
  first. Scope the walk to the trees that can hold the answer.
- Keep one whole-repository oracle test, so a narrowed scope that loses
  something fails CI instead of under-counting quietly.
- A test that passes alone but times out only alongside a heavy package is not
  a flake. Look for the shared resource; here it was disk I/O.
- Read vitest's per-test durations in the failing package's output before
  raising a budget.
