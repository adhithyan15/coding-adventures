// CWE suite for the engine as JavaScript reaches it (issue #22884).
//
// These tests call the compiled addon directly, below the TypeScript wrapper,
// so they exercise the Rust engine and node-bridge themselves.

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { createRequire } from "node:module";
import { connect } from "node:net";

interface Native {
  newServer(...args: unknown[]): {
    serve(): void;
    stop(): void;
    dispose(): void;
    localPort(): number;
  };
}

const native = createRequire(import.meta.url)("../irc_native_node.node") as Native;

const make = (over: Partial<Record<number, unknown>> = {}) => {
  const args: unknown[] = ["127.0.0.1", 0, "irc.local", ["Welcome."], "", 16];
  for (const [index, value] of Object.entries(over)) args[Number(index)] = value;
  return native.newServer(...args);
};
const PORT = 1;
const NAME = 2;
const MOTD = 3;
const PASSWORD = 4;
const MAX_CONNECTIONS = 5;

describe("native engine guards", () => {
  it("CWE-93: refuses CR, LF and NUL in configuration", () => {
    for (const bad of ["\r", "\n", "\r\n", "\0"]) {
      const text = `hi${bad}ERROR :injected`;
      expect(() => make({ [MOTD]: [text] })).toThrow(/MOTD line 0/);
      expect(() => make({ [NAME]: text })).toThrow(/server name/);
      expect(() => make({ [PASSWORD]: text })).toThrow(/OPER password/);
    }
  });

  it("CWE-770: refuses a huge array length without aborting", () => {
    expect(() => make({ [MOTD]: new Array(2 ** 32 - 1) })).toThrow(/exceeds the limit of 1000/);
    expect(() => make({ [MOTD]: new Array(1001).fill("x") })).toThrow(/exceeds the limit/);
  });

  it("CWE-20: rejects elements that are not strings and lets a getter's error through", () => {
    expect(() => make({ [MOTD]: ["a", 7] })).toThrow(/must be a string/);
    const trapped: string[] = [];
    Object.defineProperty(trapped, 0, {
      get() {
        throw new Error("getter threw");
      },
    });
    expect(() => make({ [MOTD]: trapped })).toThrow("getter threw");
  });

  it("CWE-190: rejects numbers instead of coercing them", () => {
    for (const port of [Number.NaN, -1, 0.5, 65536, 2 ** 32 + 1, "6667"]) {
      expect(() => make({ [PORT]: port })).toThrow(/port must be/);
    }
    for (const max of [Number.NaN, 0, 1.5, 2 ** 32 + 1]) {
      expect(() => make({ [MAX_CONNECTIONS]: max })).toThrow(/maxConnections/);
    }
  });

  it("CWE-93: a welcome never carries a forged line", async () => {
    const server = make({ [MOTD]: ["first", "second"] });
    server.serve();
    try {
      const received = await new Promise<string>((resolve, reject) => {
        const socket = connect(server.localPort(), "127.0.0.1", () => {
          socket.write("NICK alice\r\nUSER alice 0 * :A\r\nPRIVMSG alice :x\rERROR :injected\r\nPING :done\r\n");
        });
        let text = "";
        socket.on("data", (chunk) => {
          text += chunk.toString("utf8");
          if (text.includes("PONG")) {
            socket.destroy();
            resolve(text);
          }
        });
        socket.on("error", reject);
      });
      expect(received).toContain("Message refused");
      expect(received).not.toContain("injected");
      for (const line of received.split("\r\n")) expect(line).not.toMatch(/[\r\n]/);
    } finally {
      server.stop();
      server.dispose();
    }
  });
});
