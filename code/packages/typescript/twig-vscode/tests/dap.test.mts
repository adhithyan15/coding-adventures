// Unit tests for twig-vscode (dap.ts, lsp.ts, extension.ts).
//
// The `vscode` module is not available in unit tests (it is injected by the
// VS Code runtime).  We stub Module._load for `vscode` and
// `vscode-languageclient/node` before requiring the compiled CJS modules so
// everything loads cleanly in Node without Vitest.

import { createRequire } from "node:module";
import { after, describe, expect, it, vi } from "@coding-adventures/test-bootstrap";

const require = createRequire(import.meta.url);
const Module = require("node:module") as {
  _load: (request: string, parent: unknown, isMain: boolean) => unknown;
};

const registeredFactories: Array<{ type: string; factory: { createDebugAdapterDescriptor: (session: unknown) => unknown } }> = [];
const clientCalls: { started: number; stopped: number; shouldFailStart: boolean } = {
  started: 0,
  stopped: 0,
  shouldFailStart: false,
};

const vscodeStub = {
  workspace: {
    getConfiguration: vi.fn(() => ({
      get: vi.fn((_key: string, fallback: unknown) => fallback),
    })),
  },
  debug: {
    registerDebugAdapterDescriptorFactory: vi.fn(
      (type: string, factory: { createDebugAdapterDescriptor: (session: unknown) => unknown }) => {
        const entry = { type, factory };
        registeredFactories.push(entry);
        return { dispose: () => undefined };
      },
    ),
  },
  DebugAdapterExecutable: class {
    constructor(
      public readonly command: string,
      public readonly args: string[],
    ) {}
  },
};

const languageClientStub = {
  TransportKind: { stdio: 0 },
  LanguageClient: class {
    async start(): Promise<void> {
      if (clientCalls.shouldFailStart) {
        throw new Error("missing server");
      }
      clientCalls.started += 1;
    }

    async stop(): Promise<void> {
      clientCalls.stopped += 1;
    }
  },
};

const originalLoad = Module._load;
Module._load = function (request: string, parent: unknown, isMain: boolean): unknown {
  if (request === "vscode") {
    return vscodeStub;
  }
  if (request === "vscode-languageclient/node") {
    return languageClientStub;
  }
  return originalLoad.call(this, request, parent, isMain);
};

after(() => {
  Module._load = originalLoad;
});

const { LANGUAGE_NAME, registerDebugAdapter } = require("../src/dap.js") as typeof import("../src/dap.js");
const { startLanguageClient, stopLanguageClient } = require("../src/lsp.js") as typeof import("../src/lsp.js");
const { activate, deactivate } = require("../src/extension.js") as typeof import("../src/extension.js");

describe("dap — LANGUAGE_NAME", () => {
  it("is the string 'Twig'", () => {
    expect(LANGUAGE_NAME).toBe("Twig");
  });

  it("is a non-empty string", () => {
    expect(typeof LANGUAGE_NAME).toBe("string");
    expect(LANGUAGE_NAME.length).toBeGreaterThan(0);
  });

  it("registers the debug adapter factory and builds DebugAdapterExecutable", () => {
    const context = { subscriptions: [] as unknown[] };
    registerDebugAdapter(context as never);
    expect(context.subscriptions.length).toBe(1);
    expect(registeredFactories.length).toBe(1);
    const descriptor = registeredFactories[0]!.factory.createDebugAdapterDescriptor({}) as {
      command: string;
      args: string[];
    };
    expect(descriptor.command).toBe("twig-dap");
    expect(descriptor.args).toEqual([]);
  });
});

describe("lsp & extension lifecycle", () => {
  it("starts and stops the language client", async () => {
    await startLanguageClient({ subscriptions: [] } as never);
    expect(clientCalls.started).toBe(1);
    await stopLanguageClient();
    expect(clientCalls.stopped).toBe(1);
    // Second stop is a no-op when client is already cleared.
    await stopLanguageClient();
    expect(clientCalls.stopped).toBe(1);
  });

  it("activates and deactivates the extension cleanly even if LSP start fails", async () => {
    clientCalls.shouldFailStart = true;
    const context = { subscriptions: [] as unknown[] };
    await activate(context as never);
    await new Promise((resolve) => setTimeout(resolve, 10));
    expect(context.subscriptions.length).toBe(1);
    clientCalls.shouldFailStart = false;
    await deactivate();
  });
});
