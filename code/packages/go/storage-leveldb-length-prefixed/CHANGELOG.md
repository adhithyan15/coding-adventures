# Changelog

## Unreleased

- Add a bounded, allocation-free reader for LevelDB length-prefixed fields.
- Return exact-capacity borrowed payloads and preserve lower varint errors.
- Add a bounded encoder for canonical detached LevelDB length-prefixed fields.
