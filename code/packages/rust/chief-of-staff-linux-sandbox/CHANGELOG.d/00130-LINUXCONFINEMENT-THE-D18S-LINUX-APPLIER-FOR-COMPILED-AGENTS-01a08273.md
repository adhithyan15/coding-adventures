- `LinuxConfinement`, the D18S Linux applier for compiled agents (build step
  4; #13980 P2.4).
  - `prepare(plan, executable)` checks the plan (`launch_preconditions`, a
    Linux plan, only exact `Direct` fs read and write grants). It then
    builds, in the parent, a Landlock ruleset and a seccomp-BPF program.
  - `apply(&mut command)` runs `chief-of-staff-spawn-isolation`, then a
    `pre_exec` hook. In the forked child, the hook sets `PR_SET_NO_NEW_PRIVS`,
    then `landlock_restrict_self`, then `seccomp(SET_MODE_FILTER)`. Any
    failure refuses the spawn.
