# Portfolio checks registry

One JSON file per check. `code/scripts/portfolio_checks.py` runs them all from
the `contracts` CI job, so **adding a check adds a file here and never edits
`.github/workflows/ci.yml`**. A ci.yml edit makes CI run every gate (the full
34-job matrix with macOS), and parallel PRs appending steps there conflicted.

```json
{
  "description": "One sentence: what the check protects.",
  "commands": [
    ["code/scripts/my_check.py", "--check"],
    ["-m", "unittest", "discover", "-s", "code/scripts/tests", "-p", "test_my_check.py"]
  ]
}
```

Rules, enforced by the runner (it fails closed):

- File names are lowercase words joined by dashes, ending `.json`.
- Keys are exactly `description` and `commands`.
- Each command is the argument list for Python: either a `code/scripts/*.py`
  file that exists, or exactly `-m unittest discover -s code/scripts/tests -p
  test_<name>.py` for a test file that exists. No shell, no other programs.

Run locally: `python3 code/scripts/portfolio_checks.py` (or `--list`).

Direct Python children always receive `-B`, so automatic import bytecode writes
are disabled without relying on caller flags or environment. Script checks keep
`-I`; unittest discovery keeps its normal path handling. Existing cache reads,
explicit file writes and descendant interpreters are outside this guarantee.
This is workflow cache hygiene, not filesystem confinement or release approval.
