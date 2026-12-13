---
category: Security boundaries
---

# Acquire fallible supervision resources before spawning a child

KILN09 initially spawned its compiler child before allocating a pipe selector
and entering the cleanup guard. Descriptor exhaustion during selector creation
could therefore leave a live child and open pipes without an owner to reap or
close them. Successful process tests did not exercise that setup failure.

Allocate fallible supervision resources before spawning, close them if spawn
fails, and guard every post-spawn operation immediately. Cleanup must attempt
child termination/wait and every handle close even if an earlier cleanup action
raises. Inject selector, spawn and later-setup failures; verify no child starts
without supervision and no failed close skips another resource.
