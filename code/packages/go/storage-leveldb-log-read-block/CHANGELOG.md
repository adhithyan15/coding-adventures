# Changelog

## Unreleased

- Add a bounded one-block ReaderAt opener with exact error forwarding, aligned
  EOF handling, and private cursor ownership.
- Add an opt-in one-block opener that exposes the checked replay cursor while
  preserving the strict opener's behavior.
