## Unreleased: release check survives optimize

### Security

- The release check no longer uses `assert`, which `PYTHONOPTIMIZE` strips,
  so it could pass a probe-enabled library. The BUILD runs it against one as a
  negative control, and fails if there is no library to copy.
