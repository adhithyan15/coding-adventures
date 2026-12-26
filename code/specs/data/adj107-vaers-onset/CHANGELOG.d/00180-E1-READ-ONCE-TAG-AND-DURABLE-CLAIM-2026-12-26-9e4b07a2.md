## E1: read-once tag, durable claim, decisions copied home (2026-12-26)

- Dated amendment (README 19.22): every arm's per-row test decisions are copied to the owner's
  Mac with the adjudication files (private, never committed); the owner pushes the tag
  `e1-test-run-started` before the run, so a second machine can see that one started; the wipe
  needs the owner's `wipe`; run logs are private.
- `e1/e1_run.py`: the claim fsyncs the directories of both records, not only the files, before
  any test row is read, and stops if it cannot. The fsync function is a parameter.
- `.gitignore`: `*.jsonl`, `adjudication.*`, `round*.json`, `dev-tags-*`, `cands*`, `*.log`
  and `*.err` are ignored in this folder. No tracked file matches them.
- No bar, criterion, arm, model or carried-over file changed. No arm has been scored on 2018
  test.
