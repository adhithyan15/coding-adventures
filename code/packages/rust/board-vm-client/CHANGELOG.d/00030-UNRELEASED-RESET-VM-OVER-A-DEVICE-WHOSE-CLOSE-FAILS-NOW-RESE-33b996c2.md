## Unreleased — RESET_VM over a device whose close fails now resets

- Test only. The device-backed RESET_VM test expected the first RESET_VM
  after a failing pin close to fail. The device now runs its fault-stop
  hook and forgets the pin (BVM22, "When release fails"), so RESET_VM
  resets at once; the test, renamed
  `reset_vm_cleans_up_device_runtime_even_when_a_close_fails`, checks that.
  The client's handling of a cleanup error from RESET_VM is still checked
  by `reset_vm_returns_correlated_cleanup_error_and_can_retry`.
