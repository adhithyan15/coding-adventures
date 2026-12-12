# Changelog

## Unreleased

- Add bounded whole-catalog recovery including the newest writable WAL.
- Add single-owner writable WAL recovery that replays an ordered prefix and
  restores the newest selected log for held WAL writing.
