- The host is spawned through `chief_of_staff_spawn_isolation::spawn`,
  under the process-wide spawn lock (D18S P2.8b-1), so on Windows it is
  never created inside the applier's inheritable span.
