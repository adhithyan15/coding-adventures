- Tests: "while a board runs, other processes keep being scheduled" required
  every one of 40 ticks to come within 100 ms, and failed when the operating
  system preempted the VM on a loaded machine (180 ms at a load average of
  about 100). It now requires 30 of the 40.
