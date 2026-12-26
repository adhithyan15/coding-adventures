## Windows test build

- Imports used only by unix tests are gated with those tests, so the Windows
  build passes with `-D warnings`.
- Two decoder-path tests (CWE-426 relative names, CWE-78 shell syntax) use a
  copy of the toy-gallery binary instead of a shell script, so they run on
  Windows too. The environment-inheritance test needs `/bin/sh` and is unix
  only.
