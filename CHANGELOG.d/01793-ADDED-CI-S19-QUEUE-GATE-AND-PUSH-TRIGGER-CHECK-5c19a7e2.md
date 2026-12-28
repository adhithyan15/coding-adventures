### CI-S19: a queue gate and a push-trigger check, run by hand

- `code/scripts/ci_queue_gate.py` (read-only) says whether a pull request may be
  released: fewer than 50 live queued runs (queued over 24 hours is a ghost), at
  least one run in progress, no queued checks on the caller's or coordinator's
  open PRs (`--pr-author`, `--prs`), and fewer than 50 open PRs. Anything it
  cannot read closes the gate. These are the release queue's numbers (#23732),
  stricter than the 75 in CI-S19 as first merged.
- `code/scripts/ci_push_triggers.py` fails when a workflow could run on a plain
  branch push: `push` to a branch other than `main`, `create`, `delete`,
  `check_suite`, `check_run`, `status`, or a `workflow_run` chained from one.
- Neither is a portfolio check or a per-PR CI check.
- Hardening after security review. The gate refuses truncated listings (open
  PRs are cross-checked against a search count), takes "now" from the server's
  `Date` and refuses over 5 minutes of clock skew, and validates `--pr-author`;
  an author with no open PR closes it unless `--allow-no-own-prs`. The trigger
  check refuses line terminators other than `\n` or `\r\n`, symlinks and
  non-regular files, and bounds each read.
