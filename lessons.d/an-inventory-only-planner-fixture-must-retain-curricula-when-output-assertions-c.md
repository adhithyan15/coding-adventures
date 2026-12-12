---
category: Testing & coverage
---

# An inventory-only planner fixture must retain curricula when output assertions count tracks

**What went wrong.** I changed the unreadable-inventory plan test to use the existing
inventory-only fixture. It copied inventory ledgers and created empty track directories,
but the unchanged output assertions count real curricula and registered tracks. The
planner correctly reported `0 tracks` and the fixture test failed, even though the
inventory refusal itself was reached.

**The fix.** The full planner unconditionally loads lessons and authored curricula.
Curriculum membership owners must match real lesson filenames exactly, so an honest
fixture that preserves this test's output assertions also needs the source lessons and
all matching membership owners. That is the full corpus dependency. The test was
restored to the shared real-corpus fixture rather than fabricating empty curricula or
relaxing its assertions.

**What to do differently.** Before replacing a corpus fixture with a narrower one,
trace every input of the command and every field its assertions inspect. A failure
boundary may be inventory-only, while a full rendered summary still depends on real
registry, curriculum, membership, and lesson inputs. If preserving those inputs
erases the measured savings, reject the fixture optimization and keep the complete
contract.
