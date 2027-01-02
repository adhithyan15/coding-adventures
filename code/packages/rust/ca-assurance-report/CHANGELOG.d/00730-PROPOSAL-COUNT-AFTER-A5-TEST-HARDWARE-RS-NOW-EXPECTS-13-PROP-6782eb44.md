- **Proposal count after A5.** `test_hardware.rs` now expects 13 proposed ids: A5 (#22228,
  #22658) added `tcb.hw-proof.boundary-check-correct` to `code/assumptions/ingot4-ids.proposed.json`,
  and the test also checks that id's bucket (`c`) and that it is not a floor. That change did not
  run this crate's tests, because the build tool does not count the proposal file as one of this
  crate's inputs (#22678), so main carried the stale count of 12. Test only.

