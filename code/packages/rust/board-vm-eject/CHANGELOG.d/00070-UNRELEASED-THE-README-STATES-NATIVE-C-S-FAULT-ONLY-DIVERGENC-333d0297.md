## Unreleased — the README states native C's fault-only divergence

- README: a "Native C ejection and release" section. `native_c` admits only
  programs that close every handle before they end, so a halt leaves the
  same pins as the interpreter. On a fault the interpreter releases and the
  ejected function leaves its pins as they are, for the firmware's fault-stop
  hook. The divergence is fault-only, recorded in BVM22, and stands until
  migration step 5. No code change.
