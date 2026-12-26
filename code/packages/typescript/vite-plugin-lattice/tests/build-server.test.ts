/**
 * build-server.test.ts — the server the plugin starts during `vite build`.
 *
 * It exists only to load the compiler through Vite, so it must not open a
 * socket: no HMR, no WebSocket.  Vite is real here; Node's own list of active
 * handles says whether anything is listening, so nothing is patched.
 */

import { createServer as createNetServer } from "node:net";
import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { latticePlugin } from "../src/index.js";

const listening = () => process.getActiveResourcesInfo().filter((kind) => kind === "TCPServerWrap").length;

type Hook = (this: { error: (m: string) => void }, code: string, id: string) => Promise<{ code: string }>;

describe("the build-time server", () => {
  it("is visible to this detector when something does listen (control)", async () => {
    const before = listening();
    const server = createNetServer();
    await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
    expect(listening()).toBe(before + 1);
    await new Promise<void>((resolve) => server.close(() => resolve()));
    // The handle leaves Node's list a turn after "close"; wait, so that the
    // next test starts from a true baseline.
    while (listening() > before) await new Promise<void>((resolve) => setImmediate(resolve));
  });

  it("compiles with real Vite and opens no listening socket", async () => {
    const before = listening();
    expect(before).toBe(0);
    const plugin = latticePlugin();
    const context = {
      error: (message: string) => {
        throw new Error(message);
      },
    };
    const result = await (plugin.transform as Hook).call(context, "$c: red; a { color: $c; }", "x.lattice");
    const during = listening();
    await (plugin.buildEnd as () => Promise<void>)();
    expect(result.code).toContain("color: red");
    expect(during).toBe(before);
  });
});
