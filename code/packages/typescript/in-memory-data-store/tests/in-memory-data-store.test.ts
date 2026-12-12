import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  array,
  bulkString,
  encode,
  errorValue,
  integer,
  simpleString,
} from "@coding-adventures/resp-protocol";
import { Store } from "@coding-adventures/in-memory-data-store-engine";
import { commandFromResp } from "@coding-adventures/in-memory-data-store-protocol";
import {
  commandToFrame,
  concatBytes,
  createInMemoryDataStore,
  encodeRespStream,
  frameToResponseText,
  ok,
} from "../src/index.js";

describe("in-memory-data-store", () => {
  it("executes RESP frames end to end", () => {
    const store = createInMemoryDataStore();
    const frame = array([bulkString("PING")]);

    expect(store.executeFrame(frame)).toEqual(simpleString("PONG"));
    expect(store.executeFrame(simpleString("PING")).kind).toBe("error");
    expect(store.executeFrame(array([integer(123)])).kind).toBe("error");
  });

  it("processes multiple RESP commands and encodes responses", () => {
    const store = createInMemoryDataStore();
    const first = encode(array([bulkString("SET"), bulkString("counter"), bulkString("1")]));
    const second = encode(array([bulkString("GET"), bulkString("counter")]));
    const input = concatBytes([first, second]);

    const responses = store.process(input);
    expect(responses).toEqual([simpleString("OK"), bulkString("1")]);

    const wire = store.handle(encode(array([bulkString("INCR"), bulkString("counter")])));
    expect(new TextDecoder().decode(wire)).toBe(":2\r\n");
  });

  it("ignores blank RESP arrays", () => {
    const store = createInMemoryDataStore();
    expect(store.executeFrame(array([]))).toBeNull();
  });

  it("can translate commands before execution", () => {
    const command = commandFromResp(array([bulkString("PING")]));
    expect(command).toEqual({ name: "PING", args: [] });
    expect(commandToFrame({ name: "PING", args: [] })).toEqual(array([bulkString("PING")]));
    expect(commandToFrame({ name: "ECHO", args: ["hi"] })).toEqual(
      array([bulkString("ECHO"), bulkString("hi")]),
    );
  });

  it("supports modules, command helpers, reset, and response formatting", () => {
    const store = createInMemoryDataStore({ store: Store.empty() });
    store.registerModule({
      register(engine) {
        engine.registerCommand("HELLO", (s) => [s, simpleString("WORLD")]);
      },
    });
    expect(store.execute({ name: "HELLO", args: [] })).toEqual(simpleString("WORLD"));
    expect(store.executeCommand({ name: "SET", args: ["k", "v"] })).toEqual(ok());
    expect(store.executeParts(["GET", "k"])).toEqual(bulkString("v"));
    expect(store.store.exists("k")).toBe(true);

    store.reset(Store.empty());
    expect(store.store.exists("k")).toBe(false);

    expect(frameToResponseText(simpleString("OK"))).toBe("OK");
    expect(frameToResponseText(errorValue("ERR boom"))).toBe("ERR boom");
    expect(frameToResponseText(integer(42))).toBe("42");
    expect(frameToResponseText(bulkString("abc"))).toBe("abc");
    expect(frameToResponseText(bulkString(null))).toBe("(nil)");
    expect(frameToResponseText(array([bulkString("x")]))).toBe("[array:1]");
    expect(frameToResponseText({ kind: "array", value: null })).toBe("(nil)");

    const encoded = encodeRespStream([simpleString("OK"), integer(7)]);
    expect(new TextDecoder().decode(encoded)).toBe("+OK\r\n:7\r\n");
  });
});
