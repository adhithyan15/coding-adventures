import { beforeEach, describe, expect, it, vi } from "@coding-adventures/test-bootstrap";
import {
  SIMPLE_AGENT_RESPONSE_CONTENT_TYPE,
  ChannelClient,
  ChiefSdkError,
  HostRpcError,
  JsonRpcLineTransport,
  SimpleAgentRuntime,
  VaultClient,
  channel_ack,
  channel_read,
  channel_write,
  clearDefinedAgent,
  clearHostTransport,
  configureHostTransport,
  createDefinedAgentRuntime,
  defineAgent,
  vault_release_lease,
  vault_request_direct,
  vault_request_lease,
  type HostTransport,
  type JsonLineDuplex,
} from "../src/index.js";

class ScriptedLines implements JsonLineDuplex {
  readonly writes: string[] = [];
  private readonly reads: Array<string | null>;

  constructor(...reads: Array<string | null>) {
    this.reads = reads;
  }

  async readLine(): Promise<string | null> {
    return this.reads.shift() ?? null;
  }

  async writeLine(line: string): Promise<void> {
    this.writes.push(line);
  }
}

class ScriptedTransport implements HostTransport {
  readonly calls: Array<{
    method: string;
    params: Readonly<Record<string, unknown>>;
  }> = [];
  private readonly results: unknown[];

  constructor(...results: unknown[]) {
    this.results = results;
  }

  async request(
    method: string,
    params: Readonly<Record<string, unknown>>,
  ): Promise<unknown> {
    this.calls.push({ method, params });
    const result = this.results.shift();
    if (result instanceof Error) throw result;
    return result;
  }
}

async function expectRejects(
  promise: Promise<unknown>,
  expectedMessage: string,
): Promise<void> {
  let caught: unknown;
  try {
    await promise;
  } catch (err) {
    caught = err;
  }
  expect(caught instanceof Error).toBe(true);
  expect((caught as Error).message).toContain(expectedMessage);
}

beforeEach(() => {
  clearHostTransport();
  clearDefinedAgent();
});

describe("JsonRpcLineTransport", () => {
  it("writes strict requests and returns matching results", async () => {
    const lines = new ScriptedLines(
      '{"jsonrpc":"2.0","id":1,"result":{"ok":true}}',
    );
    const transport = new JsonRpcLineTransport(lines);

    expect(await transport.request("system.identity", {})).toEqual({
      ok: true,
    });
    expect(JSON.parse(lines.writes[0]!)).toEqual({
      jsonrpc: "2.0",
      id: 1,
      method: "system.identity",
      params: {},
    });
  });

  it("serializes concurrent requests and increments identifiers", async () => {
    const lines = new ScriptedLines(
      '{"jsonrpc":"2.0","id":1,"result":"first"}',
      '{"jsonrpc":"2.0","id":2,"result":"second"}',
    );
    const transport = new JsonRpcLineTransport(lines);

    expect(
      await Promise.all([
        transport.request("first", {}),
        transport.request("second", {}),
      ]),
    ).toEqual(["first", "second"]);
    expect(lines.writes.map((line) => JSON.parse(line).id)).toEqual([1, 2]);
  });

  it("preserves structured host errors", async () => {
    const lines = new ScriptedLines(
      '{"jsonrpc":"2.0","id":1,"error":{"code":-32001,"message":"CapabilityDenied","data":{"reason":"not wired"}}}',
    );
    const transport = new JsonRpcLineTransport(lines);
    const error = await transport
      .request("channel.read", {})
      .catch((cause) => cause);

    expect(error instanceof HostRpcError).toBe(true);
    expect((error as HostRpcError).code).toBe(-32001);
    expect((error as HostRpcError).data).toEqual({ reason: "not wired" });
  });

  const malformedResponseCases: Array<[string | null, string]> = [
    [null, "closed"],
    ["not json", "valid JSON"],
    ['{"id":1,"result":null}', "JSON-RPC 2.0"],
    ['{"jsonrpc":"2.0","id":2,"result":null}', "identifier"],
    ['{"jsonrpc":"2.0","id":1}', "exactly one"],
    ['{"jsonrpc":"2.0","id":1,"result":null,"error":{}}', "exactly one"],
    [
      '{"jsonrpc":"2.0","id":1,"error":{"code":"bad","message":"x"}}',
      "malformed",
    ],
  ];
  for (const [response, message] of malformedResponseCases) {
    it(`rejects malformed response ${JSON.stringify(response)}`, async () => {
      const transport = new JsonRpcLineTransport(new ScriptedLines(response));
      await expectRejects(transport.request("system.now", {}), message);
    });
  }

  it("rejects invalid local request fields", async () => {
    const transport = new JsonRpcLineTransport(new ScriptedLines());
    expect(() => transport.request("", {})).toThrow("non-empty");
    await expectRejects(
      transport.request("ok", [] as unknown as Record<string, unknown>),
      "params",
    );
  });
});

describe("ChannelClient", () => {
  it("reads null without inventing a message", async () => {
    const transport = new ScriptedTransport(null);
    expect(await new ChannelClient(transport).read("inbox")).toBeNull();
    expect(transport.calls).toEqual([
      { method: "channel.read", params: { channel_id: "inbox" } },
    ]);
  });

  it("decodes lossless metadata and binary payloads", async () => {
    const transport = new ScriptedTransport({
      message_id: "0198-message",
      sequence: "9007199254740993",
      timestamp_ns: "18446744073709551615",
      content_type: "application/octet-stream",
      payload_b64: "AP+AQQ==",
    });

    expect(await new ChannelClient(transport).read("inbox")).toEqual({
      id: "0198-message",
      sequence: 9007199254740993n,
      timestampNs: 18446744073709551615n,
      contentType: "application/octet-stream",
      payload: new Uint8Array([0, 255, 128, 65]),
    });
  });

  it("encodes payloads and returns the publish identity", async () => {
    const transport = new ScriptedTransport({ message_id: "0198-published" });
    const result = await new ChannelClient(transport).write(
      "outbox",
      new Uint8Array([0, 1, 2, 253, 254, 255]),
      "application/test",
    );

    expect(result).toBe("0198-published");
    expect(transport.calls).toEqual([
      {
        method: "channel.write",
        params: {
          channel_id: "outbox",
          payload_b64: "AAEC/f7/",
          content_type: "application/test",
        },
      },
    ]);
  });

  it("uses the binary default content type and acknowledges with a null result", async () => {
    const transport = new ScriptedTransport({ message_id: "published" }, null);
    const client = new ChannelClient(transport);
    await client.write("outbox", new Uint8Array());
    expect(await client.ack("inbox", "message")).toBeUndefined();
    expect(transport.calls[0]!.params.content_type).toBe(
      "application/octet-stream",
    );
    expect(transport.calls[1]).toEqual({
      method: "channel.ack",
      params: { channel_id: "inbox", message_id: "message" },
    });
  });

  const malformedChannelReadCases: Array<[unknown, string]> = [
    [{}, "message_id"],
    [
      {
        message_id: "m",
        sequence: 1,
        timestamp_ns: "0",
        content_type: "x",
        payload_b64: "",
      },
      "sequence",
    ],
    [
      {
        message_id: "m",
        sequence: "01",
        timestamp_ns: "0",
        content_type: "x",
        payload_b64: "",
      },
      "sequence",
    ],
    [
      {
        message_id: "m",
        sequence: "0",
        timestamp_ns: "-1",
        content_type: "x",
        payload_b64: "",
      },
      "timestamp",
    ],
    [
      {
        message_id: "m",
        sequence: "0",
        timestamp_ns: "0",
        content_type: "x",
        payload_b64: "%%%=",
      },
      "base64",
    ],
  ];
  for (const [result, message] of malformedChannelReadCases) {
    it(`rejects malformed channel.read result ${JSON.stringify(result)}`, async () => {
      await expectRejects(
        new ChannelClient(new ScriptedTransport(result)).read("inbox"),
        message,
      );
    });
  }

  it("rejects malformed write and ack results", async () => {
    await expectRejects(
      new ChannelClient(new ScriptedTransport(null)).write(
        "out",
        new Uint8Array(),
      ),
      "object",
    );
    await expectRejects(
      new ChannelClient(new ScriptedTransport({})).ack("in", "msg"),
      "must be null",
    );
  });

  it("rejects invalid arguments before calling the host", async () => {
    const client = new ChannelClient(new ScriptedTransport());
    await expectRejects(client.read(""), "channelId");
    await expectRejects(
      client.write("out", "bad" as unknown as Uint8Array),
      "Uint8Array",
    );
    await expectRejects(
      client.write("out", new Uint8Array(), ""),
      "contentType",
    );
    await expectRejects(client.ack("in", ""), "messageId");
  });
});

describe("module-level channel API", () => {
  it("fails closed until configured", () => {
    expect(() => channel_read("inbox")).toThrow("not configured");
    expect(() =>
      configureHostTransport(null as unknown as HostTransport),
    ).toThrow("transport");
  });

  it("delegates read, write, and ack to the configured transport", async () => {
    const transport = new ScriptedTransport(null, { message_id: "new" }, null);
    configureHostTransport(transport);

    expect(await channel_read("in")).toBeNull();
    expect(
      await channel_write("out", new Uint8Array([65]), "text/plain"),
    ).toBe("new");
    expect(await channel_ack("in", "old")).toBeUndefined();
    expect(transport.calls.map((call) => call.method)).toEqual([
      "channel.read",
      "channel.write",
      "channel.ack",
    ]);
  });
});

describe("VaultClient", () => {
  it("requests an opaque lease and redacts its bearer reference from diagnostics", async () => {
    const transport = new ScriptedTransport({
      vault_ref: "vault-ref-secret-bearer",
      expires_at_ms: 1_800_000_000_000,
    });

    const receipt = await new VaultClient(transport).requestLease(
      "bank-creds",
      10_000,
    );

    expect(transport.calls).toEqual([
      {
        method: "vault.requestLease",
        params: { name: "bank-creds", ttl_ms: 10_000 },
      },
    ]);
    expect(receipt.vault_ref).toBe("vault-ref-secret-bearer");
    expect(receipt.expires_at_ms).toBe(1_800_000_000_000);
    expect(Object.keys(receipt)).toEqual(["expires_at_ms"]);
    expect({ ...receipt }).toEqual({ expires_at_ms: 1_800_000_000_000 });
    expect(JSON.stringify(receipt)).toBe(
      '{"vault_ref":"<redacted>","expires_at_ms":1800000000000}',
    );
    expect(JSON.stringify(receipt)).not.toContain("secret-bearer");
    expect(Object.isFrozen(receipt)).toBe(true);
  });

  it("requests direct delivery and releases only through the host", async () => {
    const transport = new ScriptedTransport(null, null);
    const client = new VaultClient(transport);

    expect(
      await client.requestDirect("bank-creds", "browser-agent"),
    ).toBeUndefined();
    expect(
      await client.releaseLease("vault-ref-secret-bearer"),
    ).toBeUndefined();
    expect(transport.calls).toEqual([
      {
        method: "vault.requestDirect",
        params: {
          name: "bank-creds",
          consumer_agent_id: "browser-agent",
        },
      },
      {
        method: "vault.releaseLease",
        params: { vault_ref: "vault-ref-secret-bearer" },
      },
    ]);
  });

  const malformedLeaseCases: Array<[unknown, string]> = [
    [null, "object"],
    [{}, "vault_ref"],
    [{ vault_ref: "", expires_at_ms: 1 }, "vault_ref"],
    [{ vault_ref: 7, expires_at_ms: 1 }, "vault_ref"],
    [{ vault_ref: "ref", expires_at_ms: -1 }, "expires_at_ms"],
    [{ vault_ref: "ref", expires_at_ms: 1.5 }, "expires_at_ms"],
    [
      { vault_ref: "ref", expires_at_ms: Number.MAX_SAFE_INTEGER + 1 },
      "expires_at_ms",
    ],
    [{ vault_ref: "ref", expires_at_ms: "1" }, "expires_at_ms"],
  ];
  for (const [result, message] of malformedLeaseCases) {
    it(`rejects malformed vault.requestLease result ${JSON.stringify(result)}`, async () => {
      await expectRejects(
        new VaultClient(new ScriptedTransport(result)).requestLease("secret", 1),
        message,
      );
    });
  }

  for (const ttlMs of [0, 7_776_000_001, 1.5, Number.NaN]) {
    it(`rejects invalid lease TTL ${String(ttlMs)} before calling the host`, async () => {
      const transport = new ScriptedTransport();
      await expectRejects(
        new VaultClient(transport).requestLease("secret", ttlMs),
        "ttlMs",
      );
      expect(transport.calls).toEqual([]);
    });
  }

  it("rejects invalid arguments and malformed null acknowledgements", async () => {
    const invalid = new ScriptedTransport();
    const invalidClient = new VaultClient(invalid);
    await expectRejects(invalidClient.requestLease("", 1), "secretName");
    await expectRejects(
      invalidClient.requestDirect("secret", ""),
      "consumerAgentId",
    );
    await expectRejects(invalidClient.releaseLease(""), "vaultRef");
    expect(invalid.calls).toEqual([]);

    await expectRejects(
      new VaultClient(new ScriptedTransport({})).requestDirect(
        "secret",
        "consumer",
      ),
      "must be null",
    );
    await expectRejects(
      new VaultClient(new ScriptedTransport("ok")).releaseLease("ref"),
      "must be null",
    );
  });
});

describe("module-level Vault API", () => {
  it("fails closed until configured", () => {
    expect(() => vault_request_lease("secret", 1)).toThrow("not configured");
    expect(() => vault_request_direct("secret", "consumer")).toThrow(
      "not configured",
    );
    expect(() => vault_release_lease("ref")).toThrow("not configured");
  });

  it("delegates lease, direct delivery, and release to the configured transport", async () => {
    const transport = new ScriptedTransport(
      { vault_ref: "opaque-ref", expires_at_ms: 2_000 },
      null,
      null,
    );
    configureHostTransport(transport);

    const lease = await vault_request_lease("secret", 1_000);
    expect(lease.vault_ref).toBe("opaque-ref");
    expect(lease.expires_at_ms).toBe(2_000);
    expect(
      await vault_request_direct("secret", "consumer"),
    ).toBeUndefined();
    expect(await vault_release_lease("opaque-ref")).toBeUndefined();
    expect(transport.calls.map((call) => call.method)).toEqual([
      "vault.requestLease",
      "vault.requestDirect",
      "vault.releaseLease",
    ]);
  });
});

describe("Level 2 defineAgent runtime", () => {
  const incoming = {
    message_id: "0198-input",
    sequence: "7",
    timestamp_ns: "9007199254740993",
    content_type: "application/json",
    payload_b64: "eyJjaXR5IjoiU2VhdHRsZSJ9",
  };

  it("runs a defined one-file handler before publishing and acknowledging", async () => {
    const handler = vi.fn(async (message: { sequence: bigint; contentType: string; plaintext: string }) => {
      const body = JSON.parse(message.plaintext) as { city: string };
      expect(message.sequence).toBe(7n);
      expect(message.contentType).toBe("application/json");
      return `The weather in ${body.city} is sunny.`;
    });
    defineAgent(handler);
    const transport = new ScriptedTransport(
      incoming,
      { message_id: "0198-output" },
      null,
    );
    const runtime = createDefinedAgentRuntime(new ChannelClient(transport), {
      inputChannelId: "weather-requests",
      outputChannelId: "weather-reports",
    });

    expect(await runtime.runOnce()).toEqual({
      status: "processed",
      inputMessageId: "0198-input",
      outputMessageId: "0198-output",
      response: "The weather in Seattle is sunny.",
    });
    expect(handler.mock.calls.length).toBe(1);
    expect(transport.calls.map((call) => call.method)).toEqual([
      "channel.read",
      "channel.write",
      "channel.ack",
    ]);
    expect(transport.calls[1]!.params).toEqual({
      channel_id: "weather-reports",
      payload_b64: "VGhlIHdlYXRoZXIgaW4gU2VhdHRsZSBpcyBzdW5ueS4=",
      content_type: SIMPLE_AGENT_RESPONSE_CONTENT_TYPE,
    });
  });

  it("returns idle without invoking the handler or output channel", async () => {
    const handler = vi.fn(async () => "unused");
    const runtime = new SimpleAgentRuntime(
      new ChannelClient(new ScriptedTransport(null)),
      { inputChannelId: "in", outputChannelId: "out" },
      handler,
    );

    expect(await runtime.runOnce()).toEqual({ status: "idle" });
    expect(handler.mock.calls.length).toBe(0);
  });

  it("leaves input unacknowledged when handler or publication fails", async () => {
    const handlerFailure = new ScriptedTransport(incoming);
    const throwingRuntime = new SimpleAgentRuntime(
      new ChannelClient(handlerFailure),
      { inputChannelId: "in", outputChannelId: "out" },
      async () => {
        throw new Error("handler failed");
      },
    );
    await expectRejects(throwingRuntime.runOnce(), "handler failed");
    expect(handlerFailure.calls.map((call) => call.method)).toEqual([
      "channel.read",
    ]);

    const publishFailure = new ScriptedTransport(
      incoming,
      new HostRpcError(-32001, "CapabilityDenied"),
    );
    const publishingRuntime = new SimpleAgentRuntime(
      new ChannelClient(publishFailure),
      { inputChannelId: "in", outputChannelId: "out" },
      async () => "response",
    );
    await expectRejects(publishingRuntime.runOnce(), "CapabilityDenied");
    expect(publishFailure.calls.map((call) => call.method)).toEqual([
      "channel.read",
      "channel.write",
    ]);
  });

  it("rejects non-UTF-8 input and empty or non-string handler output", async () => {
    const nonUtf8 = { ...incoming, payload_b64: "/w==" };
    const invalidInputRuntime = new SimpleAgentRuntime(
      new ChannelClient(new ScriptedTransport(nonUtf8)),
      { inputChannelId: "in", outputChannelId: "out" },
      async () => "unused",
    );
    await expectRejects(invalidInputRuntime.runOnce(), "UTF-8");

    for (const response of ["   ", 42] as unknown[]) {
      const transport = new ScriptedTransport(incoming);
      const runtime = new SimpleAgentRuntime(
        new ChannelClient(transport),
        { inputChannelId: "in", outputChannelId: "out" },
        async () => response as string,
      );
      await expectRejects(runtime.runOnce(), "non-empty text");
      expect(transport.calls.map((call) => call.method)).toEqual([
        "channel.read",
      ]);
    }
  });

  it("preserves an acknowledgement failure after publication", async () => {
    const transport = new ScriptedTransport(
      incoming,
      { message_id: "output" },
      new HostRpcError(-32603, "ack failed"),
    );
    const runtime = new SimpleAgentRuntime(
      new ChannelClient(transport),
      { inputChannelId: "in", outputChannelId: "out" },
      async () => "response",
    );

    await expectRejects(runtime.runOnce(), "ack failed");
    expect(transport.calls.map((call) => call.method)).toEqual([
      "channel.read",
      "channel.write",
      "channel.ack",
    ]);
  });

  it("validates registration and static one-way channel wiring", () => {
    expect(() =>
      createDefinedAgentRuntime(new ChannelClient(new ScriptedTransport()), {
        inputChannelId: "in",
        outputChannelId: "out",
      }),
    ).toThrow("no Level 2");
    expect(() => defineAgent(null as unknown as () => Promise<string>)).toThrow(
      "function",
    );
    expect(
      () =>
        new SimpleAgentRuntime(
          new ChannelClient(new ScriptedTransport()),
          { inputChannelId: "same", outputChannelId: "same" },
          async () => "response",
        ),
    ).toThrow("different");
    expect(
      () =>
        new SimpleAgentRuntime(
          new ChannelClient(new ScriptedTransport()),
          { inputChannelId: "", outputChannelId: "out" },
          async () => "response",
        ),
    ).toThrow("inputChannelId");
  });

  it("allows exactly one handler definition per wrapper process", async () => {
    defineAgent(async () => "first");
    const first = createDefinedAgentRuntime(
      new ChannelClient(
        new ScriptedTransport(incoming, { message_id: "one" }, null),
      ),
      { inputChannelId: "in", outputChannelId: "out" },
    );

    const firstResult = await first.runOnce();
    expect(firstResult.status).toBe("processed");
    if (firstResult.status === "processed") {
      expect(firstResult.response).toBe("first");
    }
    expect(() => defineAgent(async () => "second")).toThrow("already defined");
  });
});
