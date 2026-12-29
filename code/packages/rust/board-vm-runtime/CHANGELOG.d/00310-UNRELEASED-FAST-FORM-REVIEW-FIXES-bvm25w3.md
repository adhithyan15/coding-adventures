## Unreleased — the fast form after review (BVM25 work item 3)

- Fixed: a bridged call with no result at a full stack got no image
  (`ImageCheckFailed`).
- The image check also refuses work after a call emitted without its check
  point (`CheckError::CheckPoint`).
- `ImageKey` holds the whole `Port` instead of `max_stack`; a run takes its
  port from the key.
- New reason `NoImage::CallWouldFault` for a constant operand that must fault.
- `replay` returns a small `Hit` and leaves the picture in the `Workspace`;
  the image check's storage is in the `Workspace` too.
- `translate_with`, `load_unchecked`, `restore_cursor` and `step_bound` are
  behind `fast-test-hooks`, a compile error for a board target.
- Tests run at `MAX_STACK` 16 and 32 and add: programs that keep values
  across joins, one test per image check rule, every single-byte mutation
  judged against a second statement of the rules, and forged images on a board
  with fewer capabilities with every HAL token checked.
