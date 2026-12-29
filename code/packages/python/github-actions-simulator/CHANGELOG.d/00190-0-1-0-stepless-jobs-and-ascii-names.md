### Fixed

- A job with only `uses:` (a reusable workflow), or with an empty `steps:`,
  loads again and is `unresolved`, instead of being refused as unloadable.

### Security

- An artifact name with a non-ASCII character makes a workflow `unresolved`.
