---
category: Testing & coverage
---

# Pure manifest tests must not read a mutable output that BUILD clears

D174 clears the package's evidence manifest before the positive harness run. If
Cargo admission refuses before the one-use launch permit, the harness cannot
write a replacement. Pure Python parser and roster tests that then open the
package-global manifest fail based on build ordering rather than the behavior
they are testing.

Give pure tests a test-only immutable reference emitted by the real writer from
pinned fixture inputs. Verify its file digest and source/spec pins, and identify
it clearly as test input rather than accepted evidence. Keep integration tests
on the fresh package output and let a missing live manifest fail the build.
Never synthesize manifest rows or turn missing output into a skip.
