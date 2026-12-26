## Summary

REPO01 1b, first part: doc-shard's validation campaign.

- **Strict UTF-8.** The file port decodes strictly. `readFileSync(path, "utf8")` silently turned invalid bytes into U+FFFD, so a document could be rewritten with changed bytes while `--check` passed. Two real shards in `mosaic-emit-xaml`'s changelog held byte 0x97 (the Windows-1252 em dash) and are repaired here.
- **One-line refusals.** Every refusal the CLI meets is reported as one line, `doc-shard-cli: <message>`, not a Node stack trace. `--check` reports each document's failure separately, so one broken document no longer hides the rest.
- **Property and fuzz tests, each failure naming its seed:**
  - 20,000 hostile headings always give a safe file name.
  - 10,000 generated documents round-trip byte for byte, across every split shape.
  - 15,000 arbitrary strings never crash the splitter.
  - Generated documents written through the real file port stay in its granted scope.
- `tsconfig.json` lists each source file, so `check_source_list.py` passes.

Stacked on the REPO01 1a PR; deliver after it merges.

Tests: 955 of 955.


Also on this shelf:
- **Differential** against the pre-move code at 1c68bcf486: 64,177 pure-function comparisons and 704 file-reading comparisons over all 176 registered documents. There were no mismatches. Each harness catches a one-character perturbation.
- A subdirectory, other non-file entry, or link of any name inside a `.d/` is now refused. Before, these were silently skipped.
- 958 of 958 tests pass; 99.71% lines and 98.59% branches.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_01AFQKxb1oUEULoQcWY6Ee4b
