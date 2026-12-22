- Restore full-target coverage measurement, replacing the `--lib` scoping added
  when this SIGILL was first hit. That change concluded the integration target
  was "unmeasurable by construction"; that holds only for the ptrace engine, and
  switching engines measures it. Corrected here rather than left standing.
