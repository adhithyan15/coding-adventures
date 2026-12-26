- Give the "retires and cleanly relaunches after an init timeout" case in
  `tests/host.test.ts` the file's usual 1000 ms request deadline instead of
  30 ms. The deadline covers every request on the host, so the relaunched
  plugin's `announce` had only 30 ms and timed out on a loaded
  `windows-2025` runner (seen on PR #22656, which does not touch this
  package). The ignored `init` still ends after about a second. No source
  change.
