# `internal/host` no longer uses fmt

`internal/host`, the CI-host adapters (GitHub Actions and the plain-text local and untrusted hosts), no longer uses `fmt` (KILN18 §3.5.1, issue #21842), and its entry leaves `fmtBaseline`. That removes 10 references and one directory: the baseline goes from 1,488 references in 14 directories to 1,478 in 13. If the recmerge slice (#22368) lands first, it goes from 1,482 in 13 to 1,472 in 12.

- **A new `messages.go` holds every string the package writes**, as constants:
  - the four errors that come from reading GitHub's event file;
  - the workflow-command markers;
  - the prefixes of plain reports.
  The four errors are now sentinel values built once (the size limit is formatted with `strconv`), so callers can match them with `errors.Is`.
- **Each report line is now written with one `io.WriteString`** through `writeLine`. That is one `Write` per line, as `fmt.Fprintln` and `fmt.Fprintf` did. The write error is still ignored, as before.
- **Tests:**
  - `TestMessagesMatchTheFmtOutput` builds the expected bytes with the old fmt calls. It covers every error and every report level, including titles, multi-line messages, `%` signs and text that needs escaping or defusing, for both the GitHub and plain writers.
  - `TestReportWritesOneLinePerWrite` checks the write granularity.
  - `TestEventErrorsAreTheSentinels` checks which error each bad event file gives.
  - Negative controls: changing one message constant fails the identity test, and putting fmt back fails `TestFmtRatchet`.
