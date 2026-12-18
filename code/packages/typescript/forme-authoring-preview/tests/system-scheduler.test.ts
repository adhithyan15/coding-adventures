/**
 * The real adapter is the one place that touches the host clock, so it gets
 * a narrow smoke test with genuine (very short) timers.  The coordinator
 * itself is never tested this way.
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { createSystemScheduler } from "../src/system-scheduler.js";

describe("createSystemScheduler", () => {
  it("fires a callback after the delay", async () => {
    const scheduler = createSystemScheduler();
    await new Promise<void>(resolve => { scheduler.setTimeout(resolve, 1); });
  });

  it("does not fire a cleared callback", async () => {
    const scheduler = createSystemScheduler();
    let fired = false;
    const handle = scheduler.setTimeout(() => { fired = true; }, 1);
    scheduler.clearTimeout(handle);
    await new Promise<void>(resolve => { scheduler.setTimeout(resolve, 10); });
    expect(fired).toBe(false);
  });
});
