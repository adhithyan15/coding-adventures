import { BoardVmError } from "./errors.js";
import { decodeUleb128, encodeUleb128 } from "./codec.js";
import { DEFAULT_MAX_FRAME_PAYLOAD } from "./validation.js";
import { assertUint8Array, copyUint8Array, requireByte, requireFrameLimit, requireObjectFields, requireString, requireU16, requireU32, uint8ArrayLength } from "./validation.js";

const encoder = new TextEncoder();
const fatalDecoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

export interface Hello {
  readonly minVersion: number;
  readonly maxVersion: number;
  readonly hostName: string;
  readonly hostNonce: number;
}

export interface HelloAck {
  readonly selectedVersion: number;
  readonly boardName: string;
  readonly runtimeName: string;
  readonly hostNonce: number;
  readonly boardNonce: number;
  readonly maxFramePayload: number;
}

export interface Ping {
  readonly nonce: number;
}

export type Pong = Ping;

export function encodeHello(value: Hello, maxPayload = DEFAULT_MAX_FRAME_PAYLOAD): Uint8Array {
  const max = requireFrameLimit(maxPayload);
  const fields = requireObjectFields(value, ["minVersion", "maxVersion", "hostName", "hostNonce"], "HELLO");
  const minVersion = requireByte(fields.minVersion, "minVersion");
  const maxVersion = requireByte(fields.maxVersion, "maxVersion");
  const hostName = encodeString(fields.hostName, "hostName", max);
  const hostNonce = requireU32(fields.hostNonce, "hostNonce");
  const size = 2 + encodedLengthPrefixSize(hostName.length) + hostName.length + 4;
  if (size > max) throw new BoardVmError("PayloadTooLarge", "HELLO payload exceeds maxFramePayload");
  const out = new Uint8Array(size);
  out[0] = minVersion;
  out[1] = maxVersion;
  let offset = 2;
  offset = writeBytes(out, offset, hostName);
  writeU32LE(out, offset, hostNonce);
  return out;
}

export function decodeHello(input: Uint8Array, maxPayload = DEFAULT_MAX_FRAME_PAYLOAD): Hello {
  const reader = new PayloadReader(input, maxPayload);
  const minVersion = reader.u8();
  const maxVersion = reader.u8();
  const hostName = reader.string();
  const hostNonce = reader.u32();
  reader.finish();
  return { minVersion, maxVersion, hostName, hostNonce };
}

export function encodeHelloAck(value: HelloAck, maxPayload = DEFAULT_MAX_FRAME_PAYLOAD): Uint8Array {
  const max = requireFrameLimit(maxPayload);
  const fields = requireObjectFields(value, ["selectedVersion", "boardName", "runtimeName", "hostNonce", "boardNonce", "maxFramePayload"], "HELLO_ACK");
  const selectedVersion = requireByte(fields.selectedVersion, "selectedVersion");
  const boardName = encodeString(fields.boardName, "boardName", max);
  const runtimeName = encodeString(fields.runtimeName, "runtimeName", max);
  const hostNonce = requireU32(fields.hostNonce, "hostNonce");
  const boardNonce = requireU32(fields.boardNonce, "boardNonce");
  const maxFramePayload = requireU16(fields.maxFramePayload, "maxFramePayload");
  const size = 1 + encodedLengthPrefixSize(boardName.length) + boardName.length +
    encodedLengthPrefixSize(runtimeName.length) + runtimeName.length + 4 + 4 + 2;
  if (size > max) throw new BoardVmError("PayloadTooLarge", "HELLO_ACK payload exceeds maxFramePayload");
  const out = new Uint8Array(size);
  out[0] = selectedVersion;
  let offset = writeBytes(out, 1, boardName);
  offset = writeBytes(out, offset, runtimeName);
  writeU32LE(out, offset, hostNonce);
  writeU32LE(out, offset + 4, boardNonce);
  writeU16LE(out, offset + 8, maxFramePayload);
  return out;
}

export function decodeHelloAck(input: Uint8Array, maxPayload = DEFAULT_MAX_FRAME_PAYLOAD): HelloAck {
  const reader = new PayloadReader(input, maxPayload);
  const selectedVersion = reader.u8();
  const boardName = reader.string();
  const runtimeName = reader.string();
  const hostNonce = reader.u32();
  const boardNonce = reader.u32();
  const maxFramePayload = reader.u16();
  reader.finish();
  return { selectedVersion, boardName, runtimeName, hostNonce, boardNonce, maxFramePayload };
}

export function encodePing(value: Ping, maxPayload = DEFAULT_MAX_FRAME_PAYLOAD): Uint8Array {
  requireFrameLimit(maxPayload);
  const fields = requireObjectFields(value, ["nonce"], "PING");
  const nonce = requireU32(fields.nonce, "nonce");
  if (maxPayload < 4) throw new BoardVmError("PayloadTooLarge", "PING payload exceeds maxFramePayload");
  const out = new Uint8Array(4);
  writeU32LE(out, 0, nonce);
  return out;
}

export function decodePing(input: Uint8Array, maxPayload = DEFAULT_MAX_FRAME_PAYLOAD): Ping {
  const reader = new PayloadReader(input, maxPayload);
  const nonce = reader.u32();
  reader.finish();
  return { nonce };
}

export function encodePong(value: Pong, maxPayload = DEFAULT_MAX_FRAME_PAYLOAD): Uint8Array {
  return encodePing(value, maxPayload);
}

export function decodePong(input: Uint8Array, maxPayload = DEFAULT_MAX_FRAME_PAYLOAD): Pong {
  return decodePing(input, maxPayload);
}

function encodeString(value: unknown, label: string, maxBytes: number): Uint8Array {
  if (typeof value !== "string") throw new BoardVmError("InvalidField", `${label} must be a string`);
  if (value.length > maxBytes) throw new BoardVmError("PayloadTooLarge", `${label} exceeds maxFramePayload`);
  const text = requireString(value, label);
  const bytes = encoder.encode(text);
  if (bytes.length > maxBytes) throw new BoardVmError("PayloadTooLarge", `${label} exceeds maxFramePayload`);
  return bytes;
}

function writeBytes(out: Uint8Array, offset: number, bytes: Uint8Array): number {
  const prefix = encodeUleb128(bytes.length);
  out.set(prefix, offset);
  out.set(bytes, offset + prefix.length);
  return offset + prefix.length + bytes.length;
}

function encodedLengthPrefixSize(length: number): number {
  return encodeUleb128(length).length;
}

function writeU16LE(out: Uint8Array, offset: number, value: number): void {
  out[offset] = value & 0xff;
  out[offset + 1] = value >>> 8;
}

function writeU32LE(out: Uint8Array, offset: number, value: number): void {
  out[offset] = value & 0xff;
  out[offset + 1] = (value >>> 8) & 0xff;
  out[offset + 2] = (value >>> 16) & 0xff;
  out[offset + 3] = Math.floor(value / 0x1_000_000) & 0xff;
}

class PayloadReader {
  private offset = 0;
  private readonly input: Uint8Array;

  constructor(input: Uint8Array, maxPayload: number) {
    assertUint8Array(input, "payload");
    const max = requireFrameLimit(maxPayload);
    const inputLength = uint8ArrayLength(input);
    if (inputLength > max) throw new BoardVmError("PayloadTooLarge", "payload exceeds maxFramePayload");
    this.input = copyUint8Array(input, inputLength);
  }

  u8(): number {
    return this.read(1)[0]!;
  }

  u16(): number {
    const bytes = this.read(2);
    return bytes[0]! | (bytes[1]! << 8);
  }

  u32(): number {
    const bytes = this.read(4);
    return bytes[0]! + bytes[1]! * 0x100 + bytes[2]! * 0x1_0000 + bytes[3]! * 0x1_000000;
  }

  string(): string {
    const length = decodeUleb128(this.input, this.offset);
    this.offset += length.bytesRead;
    const bytes = this.read(length.value);
    try {
      return fatalDecoder.decode(bytes);
    } catch (cause) {
      throw new BoardVmError("InvalidUtf8", "payload string is not valid UTF-8", undefined, { cause });
    }
  }

  finish(): void {
    if (this.offset !== this.input.length) throw new BoardVmError("TrailingBytes", "payload has trailing bytes");
  }

  private read(length: number): Uint8Array {
    if (length < 0 || this.offset + length > this.input.length) {
      throw new BoardVmError("InputTooShort", "payload ended before the declared field length");
    }
    const result = this.input.subarray(this.offset, this.offset + length);
    this.offset += length;
    return result;
  }
}
