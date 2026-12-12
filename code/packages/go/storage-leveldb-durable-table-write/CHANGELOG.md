# Changelog

## Unreleased

- Add a bounded durable writer for opaque canonical `.ldb` table bytes with
  exclusive create, exact write, file sync, close, and directory sync stages.
- Preserve monotonic file-number reservation after every create attempt and
  withhold any filesystem cleanup on uncertain outcomes.
