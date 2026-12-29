### Fixed

- The bounded RESET gate requires
  `reset_vm_cleans_up_device_runtime_even_when_a_close_fails`, the name the
  test got when BVM22 changed what a failed release does (#24276). The typed
  cleanup error stays pinned by
  `reset_vm_returns_correlated_cleanup_error_and_can_retry`.
