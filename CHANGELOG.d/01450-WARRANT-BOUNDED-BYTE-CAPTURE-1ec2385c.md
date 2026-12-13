### Warrant bounded byte capture

Added a separate typed byte-capture API to the existing Warrant negative-control helper. The API validates the exact role-bound request, preserves raw stdout and stderr bytes, and refuses inconsistent, incomplete, over-cap, or unsuccessfully cleaned-up injected-provider attempts. It does not add a native process adapter or establish OS confinement, process ownership, custody, or concurrent-drain behavior. The legacy decoded `run_command` implementation and its existing regression tests are retained unchanged.

The additive candidate passed 14 focused tests, 83 full helper/workflow tests, 83 standard-library statement-traced tests, and Ruff 0.17.4. Three externally judged finite mutants for aggregate cap, request echo, and cleanup failure were detected by their paired tests. The specification records exact statement counts and the limits of these results; no native capture or custody claim is made.
