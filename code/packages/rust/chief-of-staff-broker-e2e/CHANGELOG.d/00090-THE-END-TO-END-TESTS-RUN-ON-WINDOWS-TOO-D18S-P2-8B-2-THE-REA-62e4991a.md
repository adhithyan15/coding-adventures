- The end-to-end tests run on Windows too (D18S P2.8b-2): the real broker
  confined by the AppContainer applier, with its keys as handles.
  - On Windows, the broker is copied into a scratch directory under the
    user's temp directory, so it sits at its final path where no one else
    may change it.
  - On Windows, the key files are written owner-only with
    `write_test_secret`.
  - `alive` and `kill` use `OpenProcess`.
