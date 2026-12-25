### Fixed (tests)

- The reproducible-build test (`product-build.test.ts`: `forme clean`, then a clean build and a warm build) now has a 5-minute timeout instead of 30 seconds. On the Windows CI runner a single landing-page build takes about 21 seconds, so the clean-plus-warm pair failed with `Test timed out in 30000ms` in the Forme release (windows) gate on a PR that changed only specs. The timeout is a hang guard, not a speed gate.
