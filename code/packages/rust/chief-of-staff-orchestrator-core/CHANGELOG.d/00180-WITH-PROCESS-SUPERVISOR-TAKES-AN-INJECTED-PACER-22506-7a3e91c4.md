# Changelog

## Unreleased

- Breaking: `with_process_supervisor` takes an injected `Pacer` after the clock
  and hands it to the process supervisor, which paces a host over its frame
  budget with it (#22506).
