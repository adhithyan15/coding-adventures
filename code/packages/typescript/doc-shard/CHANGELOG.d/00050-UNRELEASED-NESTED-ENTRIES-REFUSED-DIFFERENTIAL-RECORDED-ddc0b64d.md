## Unreleased — nested entries refused, differential recorded

### Changed

- A subdirectory, socket, FIFO or device inside a `.d/` directory is
  refused, with its name quoted. Shards are read only from the directory
  itself, so anything nested below it used to drop out of the rendered
  document silently, and `--check` passed. No registered document had one
  when the rule was added (REPO01 1b decision).
- A symbolic link inside a `.d/` is refused whatever its name. Before, only
  a link named `*.md` was refused; one named `old` pointing at a directory
  was skipped. Both refusals quote the directory as well as the entry.

### Verified

- Differential against the pre-move code (`human-language-data`'s
  `doc-shard.ts` at `1c68bcf486`), on the same inputs:
  - pure functions: 64,177 comparisons over 4,000 generated and arbitrary
    documents, four split levels and four plans, with no mismatch;
  - file reading: 704 comparisons over all 176 registered documents (173
    sharded, about 8.5 MB), the old code on `node:fs` and the new one through
    its injected port, with no mismatch.

  Both harnesses report a mismatch when one side is perturbed by a single
  character (negative controls).

