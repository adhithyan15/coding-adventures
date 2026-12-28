---
category: Testing & coverage
---

# A test that panics while owning a child process leaves it holding the build's output open

`safex-regex` failed CI with every test green. A `#[should_panic]` test
started an oracle process and then panicked, as intended, without stopping it.
Dropping a `std::process::Child` does not kill it, so the `sleep 30` lived on
with the test run's standard error, and the build tool gave up on the command:
"exited but left a background process still holding its output open".

The log also showed three `thread ... panicked at` messages, which were read
as the failures. They were the expected panics of `should_panic` tests,
printed because the BUILD passes `--nocapture`. Find the `test result:` lines
and the build tool's own verdict before diagnosing a panic message.

### What to do

Give the owner of a child a `Drop` that kills and waits, and construct it
before the first thing that can panic. To test it, hand the child one end of a
pipe as standard error and require the other end to reach end of file.
`cargo test ... | cat` shows the leak locally: it does not return until the
last holder of the pipe exits.
