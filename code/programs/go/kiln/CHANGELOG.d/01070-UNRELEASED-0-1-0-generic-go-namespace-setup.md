# Unreleased — generic Go CI namespace prerequisites

- Prepare unprivileged user namespaces on the ephemeral generic Linux build
  workers when Go packages are selected, before any package execution. This
  includes dependency-triggered Kiln builds, adaptive PR workers and full builds.
- Preserve the independent strict Ubuntu sandbox lanes and all native
  assertions, residue handling and cleanup requirements. No runtime failure is
  converted to a skip or success.
- Cover the missing-setup regression, worker ordering and Linux/Go condition,
  and execute the workflow shell with an inert sudo spy to prove setup failures
  propagate while kernels without the AppArmor knob require no update.
- Bound nested-package admission by each candidate's path depth. Both regular
  and special inputs use exact ancestor membership rather than scanning every
  nested package, preserving N1's component-prefix exclusions and near names.
