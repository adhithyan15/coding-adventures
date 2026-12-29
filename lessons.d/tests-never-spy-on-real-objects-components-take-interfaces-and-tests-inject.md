---
category: Testing & coverage
---

# Tests never spy on real objects; components take interfaces and tests inject fakes, including fault-injecting ones

**Owner decision, 2026-12-25:** "We should always inject. Please do not write
any spying tests. You make the apps/components take in an interface to deal
with that and then inject it. This is the only way we are going to be able to
also inject faults into it and then drive that work to completion as well."

**What went wrong:** React tests replaced real host objects
(`vi.spyOn(HTMLCanvasElement.prototype, "getContext")`, `window.matchMedia =`,
a redefined `navigator.clipboard`), and a first plan offered an environment
mode for canvas and an optional parameter with the real object as default.

**Do this instead:**

- Give each host-facing collaborator (clipboard, matchMedia, scheduler,
  canvas, storage, fetch, random, ...) a narrow interface the component takes
  as a required parameter. Wire the real one at the app's entry.
- In tests pass fakes: well-behaved, fault-injecting (a data fault plan) and,
  where order matters, recording ones whose records are their own state.
- Ship fault tests for every injected interface with the migration.
- Never `spyOn` or wrap anything real.

See BR05 section 10 (`code/specs/BR05-react-testing-dom.md`).

**Layering (same day):** "Faults should be on top of our attempts to emulate
CWE classes of issues and prove to the best of our abilities that our
components do not suffer from that."

- First, per component: list the CWE classes that apply, emulate each with
  hostile input (`pbt`/`fuzz` where it fits), label every test with its CWE,
  and record the inapplicable classes with reasons.
- Then fault-injecting fakes on top: throw, reject, delay, oversized or
  malformed results, unavailable API.
- Say what tests cannot prove. Never report a component as free of a class.
