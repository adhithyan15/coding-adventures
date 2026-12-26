---
category: Repo policy / workflow reminders
---

# Guard lists that mirror a registry belong where the registry can generate them

### What went wrong

`DOC_SHARD_PLANS` is the registry of sharded Markdown documents. Three other
places had to list every entry again by hand:
- the books workflow's `doc_shard_globs` (forbids deleting an append-only shard);
- its `tracked_doc_monoliths` (forbids re-tracking a rendered aggregate);
- the root `.gitignore`.

All three drifted. Hindi had a plan and 72 shards but was in neither workflow
list, so a pull request deleting its whole history would have passed. Tests
were then added to pin the copies against the registry. At REPO01 1a-ii the
`.gitignore` was still missing three entries
(`storage-leveldb-read-write`, `storage-lsm-run-store`, `dom-core`), because
the pin only checked one document. The workflow lists had also ended up in a
job gated on curriculum changes, guarding 120 documents that have nothing to
do with the curriculum.

### What to do

- **Generate the list from the registry instead of copying it.** The guard
  step now runs `doc-shard-cli --list append-only-globs` and
  `--list render-targets` and feeds the output to `git diff` and
  `git ls-files`. A new plan is guarded the moment it is registered.
- **Before replacing a hand-kept list, diff it against the generated one.**
  Here both matched exactly (147 globs and 171 paths). A difference would have
  meant either a gap in the old guard or a bug in the new list.
- **Refuse an empty generated list.** `git diff -- <nothing>` matches nothing
  and passes, so a broken generator would turn the guard off silently.
- **Pin the remaining copies with the tool that reads them.** A nested
  `.gitignore` is invisible to a grep of the root file, so the test asks
  `git check-ignore --no-index` about every plan.
- **Put a guard where it always runs.** A check that protects files outside
  a workflow's path filter must live in a job with no `if:`.

