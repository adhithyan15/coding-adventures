---
category: Python
---

# Long CPU experiments need detached workers and preserved interrupted output roots

Two layout-repair preparation jobs stopped before publication. Their tracked
command sessions disappeared, both Python processes remained as zombies with
exit signal 9, and cgroup memory.events reported zero OOM events or kills. The
source of the SIGKILL was not established; do not describe it as a code failure
or claim memory exhaustion without evidence.

Preserve partial corpus roots and logs under distinct interrupted-attempt names.
Never publish or reuse a corpus without its final manifest. Relaunch authorized
long work in a separate process session with detached stdio, an exclusive launch
receipt, resource log and explicit exit-status file. Monitor actual process
state, not just existence of /proc/PID: a zombie is no longer doing work. Keep
exact optimizer checkpoints for training recovery and validate every source/data
epoch before continuing. A detached worker reduces command-session coupling; it
does not guarantee survival of a machine restart or external termination.

Do not assume the child's procfs entry is readable immediately after launch.
The initial receipt collector hit a missing task/children entry even though
the supervisor and training child were running. Use a bounded retry and verify
the observed parent/command identity before recording the actual training PID;
absence of an immediate child entry is not evidence that training exited.
