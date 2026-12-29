## Unreleased: a kept stack is rebuilt without an array of values

- `rebuild` held 32 tagged values, each with a byte buffer, on the stack. It
  now works each one out twice: once to check them all, once to push. On the
  Uno R4 `slice_fast`'s frame falls from 1,480 to 360 bytes.
- The crate's BUILD runs the library's unit tests with the fast form too.
