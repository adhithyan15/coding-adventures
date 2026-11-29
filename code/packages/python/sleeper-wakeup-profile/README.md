# Sleeper/Wakeup Profile

This package implements the detached HOS04e `process-sleeper-wakeup-v1`
profile. It composes the pure HOS04a ProcessTable and HOS04d virtual deadline
queue. Its only operations block a ready/running PID until its explicit virtual
deadline and advance that virtual time to wake expired sleepers in stable
`(deadline, timerId)` order.

The runtime package does not schedule CPU service, read a host clock, sleep,
open files, create or exit processes, cancel timers, deliver interrupts, or
connect to the HOS03 machine. Unassociated blocked records remain untouched.
Component snapshots, effects, and results are detached JSON values. A rejected
composite transition leaves process state, queue time/timers, component
histories, and profile history unchanged.

```python
from process_table import ProcessTable
from virtual_deadline_queue import TimerQueue
from sleeper_wakeup_profile import SleeperWakeupProfile

processes = ProcessTable(4, 16)
processes.apply({"kind": "create", "parentPid": None})
processes.apply({"kind": "setState", "pid": 1, "state": "ready"})
profile = SleeperWakeupProfile(processes.snapshot(), TimerQueue(4).snapshot())
profile.apply({"kind": "process.sleep", "pid": 1, "delay": 3})
profile.apply({"kind": "clock.advance", "to": 3})
```

Both fixture adapters are outside the importable package and run only from
`BUILD`/`BUILD_windows`. `replay.py` checks HOS04e policy cases directly;
`verify_machine.py` runs those same cases through the published HOS03 Machine
with a build-only profile adapter. HOS03 is a build prerequisite and is loaded
from a local source path only by that verifier; it is not a runtime or Python
package dependency. Runtime code never imports HOS03 or reads repository
fixtures.

Run `bash BUILD` on Unix or `BUILD_windows` on Windows from this package
folder. Both build fronts install the two local runtime reducers, then run
package tests and both fixture adapters. Only the final machine verifier gets
the HOS03 source path on `PYTHONPATH`.
