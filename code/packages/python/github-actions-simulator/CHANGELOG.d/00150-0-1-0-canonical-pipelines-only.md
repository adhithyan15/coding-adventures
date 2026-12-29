### Security

- Proofs now require the publishing job and the build job that feeds it to be,
  step for step, one of the canonical sequences the real workflows use
  (`shapes.py`). No other write permission, workflow `env`, `defaults` or
  `run-name` is accepted. Seven real workflows are now `unresolved`.
- I5r is proved only when the re-run check is in each publishing job, before
  the publish: "Re-run failed jobs" does not run a check in another job.
- Two downloads into equal or nested directories, any secret other than
  `GITHUB_TOKEN`, and the line breaks U+0085, U+2028 and U+2029 make a
  workflow `unresolved`.
- Two job ids with one spelling (`1` and `"1"`) are refused.

### Changed

- `load_workflow` takes `shapes=`, defaulting to the canonical shapes.
- The sim suite proves real documents only; the rewritten "deploy job only"
  workflows and their scenarios are gone.
- The `github.event_name != 'pull_request' && ...` condition left the
  allow-list: no proved workflow uses it.
