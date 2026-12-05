import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  array,
  bulkString,
  decode,
  decodeAll,
  encode,
  errorValue,
  integer,
  RespDecodeError,
  RespDecoder,
  RespEncodeError,
  simpleString,
} from "../src/index.js";

describe("resp-protocol", () => {
  it("encodes and decodes RESP2 values", () => {
    expect(decode(encode(simpleString("OK")))).toEqual({
      value: simpleString("OK"),
      consumed: 5,
    });
    expect(decode(encode(errorValue("ERR boom")))).toEqual({
      value: errorValue("ERR boom"),
      consumed: 11,
    });
    expect(decode(encode(integer(42)))).toEqual({
      value: integer(42),
      consumed: 5,
    });
    expect(decode(encode(bulkString("foo")))).toEqual({
      value: bulkString("foo"),
      consumed: 9,
    });
  });

  it("round-trips command arrays", () => {
    const frame = array([
      bulkString("SET"),
      bulkString("counter"),
      bulkString("1"),
    ]);

    expect(decode(encode(frame))).toEqual({
      value: frame,
      consumed: encode(frame).length,
    });
  });

  it("decodes inline commands and blank lines", () => {
    expect(decode("PING\r\n")).toEqual({
      value: array([bulkString("PING")]),
      consumed: 6,
    });
    expect(decode("   \r\n")).toEqual({
      value: array([]),
      consumed: 5,
    });
  });

  it("supports incremental buffering", () => {
    const decoder = new RespDecoder();
    decoder.feed("*2\r\n$4\r\nPING\r\n$5\r\nhello\r\n");
    expect(decoder.hasMessage()).toBe(true);
    expect(decoder.getMessage()).toEqual(
      array([bulkString("PING"), bulkString("hello")]),
    );
  });

  it("decodes multiple concatenated messages", () => {
    const bytes = encode(simpleString("OK"));
    const combined = new Uint8Array(bytes.length * 2);
    combined.set(bytes, 0);
    combined.set(bytes, bytes.length);

    expect(decodeAll(combined)).toEqual({
      values: [simpleString("OK"), simpleString("OK")],
      consumed: combined.length,
    });
  });

  it("encodes and decodes null bulk strings and null arrays", () => {
    expect(decode(encode(bulkString(null)))).toEqual({
      value: bulkString(null),
      consumed: 5,
    });
    expect(decode(encode(array(null)))).toEqual({
      value: array(null),
      consumed: 5,
    });
  });

  it("returns null on empty or incomplete RESP2 frames", () => {
    expect(decode("")).toBeNull();
    expect(decode("+OK")).toBeNull();
    expect(decode("-ERR")).toBeNull();
    expect(decode(":42")).toBeNull();
    expect(decode("$3")).toBeNull();
    expect(decode("$5\r\nhel")).toBeNull();
    expect(decode("*2")).toBeNull();
    expect(decode("*2\r\n+OK\r\n")).toBeNull();
    expect(decode("PING")).toBeNull();
    expect(decodeAll("+OK\r\n+PA")).toEqual({
      values: [simpleString("OK")],
      consumed: 5,
    });
  });

  it("throws RespEncodeError and RespDecodeError on malformed values", () => {
    expect(() => encode(integer(1.5))).toThrow("RESP integer values must be integers");
    expect(() => decode(":abc\r\n")).toThrow("invalid RESP integer");
    expect(() => decode("$abc\r\n")).toThrow("invalid RESP bulk string length");
    expect(() => decode("$-2\r\n")).toThrow("bulk string length cannot be negative");
    expect(() => decode("$3\r\nfooXX")).toThrow("missing trailing CRLF");
    expect(() => decode("*abc\r\n")).toThrow("invalid RESP array length");
    expect(() => decode("*-2\r\n")).toThrow("array length cannot be negative");
  });

  it("supports RespDecoder.decodeAll and throws when buffer is empty", () => {
    const decoder = new RespDecoder();
    expect(decoder.hasMessage()).toBe(false);
    let caught: unknown;
    try {
      decoder.getMessage();
    } catch (err) {
      caught = err;
    }
    expect(caught instanceof RespDecodeError).toBe(true);

    let encodeErr: unknown;
    try {
      encode(integer(1.5));
    } catch (err) {
      encodeErr = err;
    }
    expect(encodeErr instanceof RespEncodeError).toBe(true);

    expect(decoder.decodeAll("+OK\r\n")).toEqual([simpleString("OK")]);
    expect(decoder.decodeAll(":1\r\n:2")).toEqual([integer(1)]);
    expect(decoder.decodeAll("\r\n")).toEqual([integer(2)]);
    expect(decoder.hasMessage()).toBe(false);
  });
});
