## Unreleased — Linear-time jump validation

- `validate` no longer re-decodes the code from offset 0 for every jump. That cost code length times number of jumps, so a jump-dense upload could keep a microcontroller busy for a long time (denial of service).
- The code is now decoded once, by a second cursor that runs just ahead of the validator. Because a jump offset is an `i8`, a 256-bit ring (32 bytes of stack, no heap) holds every answer a jump can still need, for code of any length.
- Accept and reject decisions and error values are unchanged; a seeded differential test compares the new check with the old one, kept as a test-only reference.
