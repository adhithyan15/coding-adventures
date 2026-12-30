### Escape untrusted values in the Pages publisher log output

- `code/scripts/deploy_gh_pages.py` printed file names from the build artifact
  and the `gh-pages` branch, and `git`'s stderr, as they were. A newline
  followed by `::`, or `##[`, could inject a GitHub Actions log command (#23744).
- Every such value, including system errors that quote a file name, now goes
  through `log_value`, moved to the new `code/scripts/ci_log.py` and shared with
  `deploy_forme_pages.py`. Log lines now quote the destination directory.
- Log-injection tests cover each message that carries an outside value.
