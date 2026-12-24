---
category: Rust
---

# A healthy manifest row and a faulted member result are different observations

The unfiltered evidence writer records the healthy run. Ordinary manifest rows
contain their existing `verdict` and suite counters such as `cases` and
`discarded`; they do not necessarily include a `failure_id`. A test that
expected a failure id on an ordinary exhaustive row was asserting a field the
writer does not emit. The useful healthy checks were `zero_echo` failing with
zero cases and two discarded inputs, and `echo_is_identity` passing with two
cases.

To check the selected fault's semantic result, call the generated exhaustive
member under that actual fault separately and assert its public
`property-counterexample` verdict and case count. Keep that faulted call
separate from the unfiltered writer manifest. Then use the real negctl row to
check `caught_by` continues past the zero-case member to the later detected
member. Do not add diagnostic fields to the manifest just to simplify the test.

