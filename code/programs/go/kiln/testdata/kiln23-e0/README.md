# KILN23 E0 spike

A manual experiment for KILN23 ("engine-emitted evidence records"), issue
#23740. The spec and its Linux results are on branch
`claude/kiln23-e0-spike-1798446848` (`code/specs/KILN23-*.md`) until they merge.
This harness asks the cross-system questions of section 6 of those results on
Linux, macOS and Windows.

It asserts nothing about the answers. Nothing here is production code.

## Files

| File | Role |
|---|---|
| `../../kiln23_e0_spike_test.go` | the harness: staged tree, node runs, checks, results |
| `../../kiln23_e0_reader_unix_test.go` | the evidence reader checks, Linux and macOS |
| `../../kiln23_e0_reader_windows_test.go` | the same on Windows, and the owner observations |
| `preload.mjs` | stand-in for the `kiln-evidence` preload |
| `pbt.mjs`, `fuzz.mjs`, `test-bootstrap.mjs` | stand-ins for the three packages, evidence seams only |
| `cases/` | one `node --test` file per scenario |

The harness writes the `package.json` files into a temporary tree and lets the
npm that ships with node link the `file:` dependencies (`--offline
--ignore-scripts`). Nothing comes from a registry.

## Running it

From `code/programs/go/kiln`:

```bash
KILN23_E0_SPIKE=1 KILN23_E0_OUT=/tmp/k23-results \
  go test -count=1 -run '^TestKiln23E0Spike$' -v .
```

`KILN23_E0_SUDO=1` lets the Unix reader check use `sudo -n chown` to make a file
owned by another user when the test is not root.

On all three systems, dispatch the workflow `kiln23-e0-spike.yml` on the default
branch. Each job puts its results in the step summary and uploads
`results.json` and `results.txt`.

## Reading the results

| Status | Meaning |
|---|---|
| `as-spec` | observed what KILN23 says |
| `differs` | did not; data for the spec, the test still passes |
| `observed` | the spec only asks for the fact |
| `not-run` | this machine could not try it; the reason is given |

A green job means the harness ran. It does not mean E0 passed: read the results.

## What it does not show

- The engines are stand-ins. That one instance of the real `pbt`, `fuzz` and
  `test-bootstrap` is shared, through a run of `kiln pilot`, is still to show.
- Windows owners are read **by name** (`whoami /user`, `Get-Acl`), not from the
  open handle. Reading from a handle needs `GetSecurityInfo`
  (`golang.org/x/sys/windows`), which waits for owner review.
- The Windows reader opens each file by full path with `OPEN_REPARSE_POINT` and,
  separately, through `os.Root`. Opening relative to the held handle with that
  flag is not available in Go's standard library.
- Redefining `fullName` on `TestContext.prototype` is not tried.
