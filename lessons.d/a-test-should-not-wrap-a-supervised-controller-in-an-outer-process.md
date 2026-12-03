---
category: Testing & coverage
---

# A test should not wrap a supervised controller in an outer process timeout

The IR evidence-controller and mutant-controller tests initially launched the
Python scripts with `subprocess.run(timeout=...)`. Each controller already
launches Cargo through `warrant_negctl.run_command`, which gives that Cargo
process its own session and terminates its process group on timeout. If the
outer Python timeout fires first, it kills only the controller process; the
separately grouped Cargo process can keep running after the test reports a
timeout. That leaves unmanaged compilers and test binaries in the shared build
target.

Call the controller's real `main()` in-process from the unit test. Keep the
controller's bounded `run_command` calls intact so the component that starts a
Cargo process also owns its deadline and cleanup. A short producer script with
no descendants can still be exercised with a subprocess timeout.

