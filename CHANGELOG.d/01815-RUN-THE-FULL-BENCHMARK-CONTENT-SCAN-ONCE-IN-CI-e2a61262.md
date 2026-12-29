### Run the full benchmark content scan once in CI

- Keep the registered production scan and its fixture tests. A unit test now
  verifies the registration without repeating the full-tree scan.
