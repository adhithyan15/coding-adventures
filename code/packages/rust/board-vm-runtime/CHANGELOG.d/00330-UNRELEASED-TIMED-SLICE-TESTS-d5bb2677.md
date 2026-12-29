## Unreleased: the timed slices are tested at their boundaries

- Tests start the clock each side of the wrap and pin the wall limit, the
  poll interval, the stopped-clock sum and a backwards clock.
- The dispatch hash covers the check point after a call and ignores comments.
- `code/scripts/check_board_vm_timed_mutants.py` checks that the tests fail
  when the clock accounting is broken.
