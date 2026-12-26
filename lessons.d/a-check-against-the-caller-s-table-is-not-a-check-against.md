---
category: Security boundaries
---

# A check against the caller's table is not a check against the world when the caller is itself a sandbox

**What went wrong.** `NetlistBuilder::define_once` checks a reuse by building again in a throw-away
reference builder and comparing what it made with `self`'s modules. Inside a reuse build, `self` is
itself a reference and holds only what that build has made. A nested reference that built a module
the netlist already had, with another body, compared it with nothing and dropped it, so the reuse
accepted what a first build refuses. The layers that let an inner reference look modules **up**
carried port tables only, so there was nothing to compare bodies with.

**Fix (#23056).** The layers carry the module bodies too, and every reference compares with the
nearest enclosing builder that holds the name, out to the netlist.

**Do differently.** When a check can run inside itself, test it at depth two and three with the
conflicting object at each layer, and require the same verdict as the path without the sandbox.
