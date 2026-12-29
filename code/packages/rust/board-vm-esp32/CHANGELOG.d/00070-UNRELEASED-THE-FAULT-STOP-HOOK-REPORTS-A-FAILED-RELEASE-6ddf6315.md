## Unreleased — the fault-stop hook reports a failed release

- `fault_stop` returns whether every `release_gpio` succeeded; it still tries
  every pin after one fails. Tested with a backend whose releases all fail.
