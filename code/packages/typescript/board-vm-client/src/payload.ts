import { BoardVmError } from "./errors.js";
import { types as utilTypes } from "node:util";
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

export interface ProgramBegin {
  readonly programId: number;
  readonly format: 1;
  readonly totalLen: number;
  readonly programCrc32: number;
}

export interface ProgramChunk {
  readonly programId: number;
  readonly offset: number;
  readonly bytes: Uint8Array;
}

export interface ProgramEnd {
  readonly programId: number;
}

export interface CapabilityDescriptor {
  readonly id: number;
  readonly version: number;
  readonly flags: number;
  readonly name: string;
}

export interface CapsReport {
  readonly boardId: string;
  readonly runtimeId: string;
  readonly maxProgramBytes: number;
  readonly maxStackValues: number;
  readonly maxHandles: number;
  readonly supportsStoreProgram: boolean;
  readonly capabilities: readonly CapabilityDescriptor[];
}

export interface ErrorPayload {
  readonly code: number;
  readonly requestId: number;
  readonly programId: number;
  readonly bytecodeOffset: number;
  readonly message: string;
}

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

export function encodeProgramBegin(
  value: ProgramBegin,
  maxPayload = DEFAULT_MAX_FRAME_PAYLOAD,
): Uint8Array {
  const max = requireFrameLimit(maxPayload);
  const fields = requireObjectFields(value, ["programId", "format", "totalLen", "programCrc32"], "PROGRAM_BEGIN");
  const programId = requireU16(fields.programId, "PROGRAM_BEGIN programId");
  const format = requireByte(fields.format, "PROGRAM_BEGIN format");
  if (format !== 0x01) throw new BoardVmError("UnsupportedValue", "unsupported PROGRAM_BEGIN format", format);
  const totalLen = requireU32(fields.totalLen, "PROGRAM_BEGIN totalLen");
  const programCrc32 = requireU32(fields.programCrc32, "PROGRAM_BEGIN programCrc32");
  if (11 > max) throw new BoardVmError("PayloadTooLarge", "PROGRAM_BEGIN payload exceeds maxFramePayload");
  const out = new Uint8Array(11);
  writeU16LE(out, 0, programId);
  out[2] = format;
  writeU32LE(out, 3, totalLen);
  writeU32LE(out, 7, programCrc32);
  return out;
}

export function decodeProgramBegin(
  input: Uint8Array,
  maxPayload = DEFAULT_MAX_FRAME_PAYLOAD,
): ProgramBegin {
  const reader = new PayloadReader(input, maxPayload);
  const programId = reader.u16();
  const format = reader.u8();
  if (format !== 0x01) throw new BoardVmError("UnsupportedValue", "unsupported PROGRAM_BEGIN format", format);
  const totalLen = reader.u32();
  const programCrc32 = reader.u32();
  reader.finish();
  return { programId, format: 0x01, totalLen, programCrc32 };
}

export function encodeProgramChunk(
  value: ProgramChunk,
  maxPayload = DEFAULT_MAX_FRAME_PAYLOAD,
): Uint8Array {
  const max = requireFrameLimit(maxPayload);
  const fields = requireObjectFields(value, ["programId", "offset", "bytes"], "PROGRAM_CHUNK");
  const programId = requireU16(fields.programId, "PROGRAM_CHUNK programId");
  const offset = requireU32(fields.offset, "PROGRAM_CHUNK offset");
  const input = fields.bytes;
  assertUint8Array(input, "PROGRAM_CHUNK bytes");
  const byteLength = uint8ArrayLength(input);
  const prefixLength = ulebByteLength(byteLength);
  const size = 6 + prefixLength + byteLength;
  if (size > max) throw new BoardVmError("PayloadTooLarge", "PROGRAM_CHUNK payload exceeds maxFramePayload");
  const bytes = copyUint8Array(input, byteLength);
  const out = new Uint8Array(size);
  writeU16LE(out, 0, programId);
  writeU32LE(out, 2, offset);
  writeBytes(out, 6, bytes);
  return out;
}

export function decodeProgramChunk(
  input: Uint8Array,
  maxPayload = DEFAULT_MAX_FRAME_PAYLOAD,
): ProgramChunk {
  const reader = new PayloadReader(input, maxPayload);
  const programId = reader.u16();
  const offset = reader.u32();
  const bytes = reader.byteArray();
  reader.finish();
  return { programId, offset, bytes };
}

export function encodeProgramEnd(
  value: ProgramEnd,
  maxPayload = DEFAULT_MAX_FRAME_PAYLOAD,
): Uint8Array {
  const max = requireFrameLimit(maxPayload);
  const fields = requireObjectFields(value, ["programId"], "PROGRAM_END");
  const programId = requireU16(fields.programId, "PROGRAM_END programId");
  if (2 > max) throw new BoardVmError("PayloadTooLarge", "PROGRAM_END payload exceeds maxFramePayload");
  const out = new Uint8Array(2);
  writeU16LE(out, 0, programId);
  return out;
}

export function decodeProgramEnd(
  input: Uint8Array,
  maxPayload = DEFAULT_MAX_FRAME_PAYLOAD,
): ProgramEnd {
  const reader = new PayloadReader(input, maxPayload);
  const result = { programId: reader.u16() };
  reader.finish();
  return result;
}

export function maxProgramChunkBytes(maxPayload = DEFAULT_MAX_FRAME_PAYLOAD): number | undefined {
  const max = requireFrameLimit(maxPayload);
  if (max < 7) return undefined;
  let candidate = max - 7;
  while (6 + ulebByteLength(candidate) + candidate > max) {
    candidate -= 1;
  }
  return candidate;
}

export function encodeCapabilityDescriptor(
  value: CapabilityDescriptor,
  maxPayload = DEFAULT_MAX_FRAME_PAYLOAD,
): Uint8Array {
  const max = requireFrameLimit(maxPayload);
  const fields = requireObjectFields(value, ["id", "version", "flags", "name"], "capability descriptor");
  const id = requireU16(fields.id, "capability id");
  const version = requireByte(fields.version, "capability version");
  const flags = requireU16(fields.flags, "capability flags");
  const name = encodeString(fields.name, "capability name", max);
  const size = 2 + 1 + 2 + encodedLengthPrefixSize(name.length) + name.length;
  if (size > max) throw new BoardVmError("PayloadTooLarge", "capability descriptor exceeds maxFramePayload");
  const out = new Uint8Array(size);
  writeU16LE(out, 0, id);
  out[2] = version;
  writeU16LE(out, 3, flags);
  writeBytes(out, 5, name);
  return out;
}

export function decodeCapabilityDescriptor(
  input: Uint8Array,
  maxPayload = DEFAULT_MAX_FRAME_PAYLOAD,
): CapabilityDescriptor {
  const reader = new PayloadReader(input, maxPayload);
  const descriptor = readCapabilityDescriptor(reader);
  reader.finish();
  return descriptor;
}

export function encodeCapsReport(
  value: CapsReport,
  maxPayload = DEFAULT_MAX_FRAME_PAYLOAD,
): Uint8Array {
  const max = requireFrameLimit(maxPayload);
  const fields = requireObjectFields(
    value,
    ["boardId", "runtimeId", "maxProgramBytes", "maxStackValues", "maxHandles", "supportsStoreProgram", "capabilities"],
    "CAPS_REPORT",
  );
  const boardId = encodeString(fields.boardId, "boardId", max);
  const runtimeId = encodeString(fields.runtimeId, "runtimeId", max);
  const maxProgramBytes = requireU32(fields.maxProgramBytes, "maxProgramBytes");
  const maxStackValues = requireByte(fields.maxStackValues, "maxStackValues");
  const maxHandles = requireByte(fields.maxHandles, "maxHandles");
  if (typeof fields.supportsStoreProgram !== "boolean") {
    throw new BoardVmError("InvalidField", "supportsStoreProgram must be a boolean");
  }
  if (utilTypes.isProxy(fields.capabilities) || !Array.isArray(fields.capabilities)) {
    throw new BoardVmError("InvalidField", "capabilities must be a non-Proxy array");
  }
  const lengthDescriptor = Object.getOwnPropertyDescriptor(fields.capabilities, "length");
  if (!lengthDescriptor || !("value" in lengthDescriptor) || typeof lengthDescriptor.value !== "number") {
    throw new BoardVmError("InvalidField", "capabilities length must be an own data field");
  }
  const capabilityCount = lengthDescriptor.value;
  if (capabilityCount > Math.floor(max / 6)) {
    throw new BoardVmError("PayloadTooLarge", "capability count exceeds maxFramePayload");
  }
  const countBytes = encodeUleb128(capabilityCount);
  const baseSize = encodedLengthPrefixSize(boardId.length) + boardId.length +
    encodedLengthPrefixSize(runtimeId.length) + runtimeId.length + 4 + 1 + 1 + 1 + countBytes.length;
  if (baseSize > max) throw new BoardVmError("PayloadTooLarge", "CAPS_REPORT header exceeds maxFramePayload");
  let remaining = max - baseSize;
  let descriptorBytes = 0;
  const descriptors: Uint8Array[] = [];
  for (let index = 0; index < capabilityCount; index += 1) {
    const descriptor = Object.getOwnPropertyDescriptor(fields.capabilities, String(index));
    if (!descriptor || !("value" in descriptor)) {
      throw new BoardVmError("InvalidField", "capabilities must be dense own data elements");
    }
    const encoded = encodeCapabilityDescriptor(descriptor.value as CapabilityDescriptor, max);
    if (encoded.length > remaining) throw new BoardVmError("PayloadTooLarge", "CAPS_REPORT exceeds maxFramePayload");
    remaining -= encoded.length;
    descriptorBytes += encoded.length;
    descriptors.push(encoded);
  }
  const out = new Uint8Array(baseSize + descriptorBytes);
  let offset = writeBytes(out, 0, boardId);
  offset = writeBytes(out, offset, runtimeId);
  writeU32LE(out, offset, maxProgramBytes);
  out.set(
    [maxStackValues, maxHandles, fields.supportsStoreProgram ? 1 : 0],
    offset + 4,
  );
  offset += 7;
  out.set(countBytes, offset);
  offset += countBytes.length;
  for (const descriptor of descriptors) {
    out.set(descriptor, offset);
    offset += descriptor.length;
  }
  return out;
}

export function decodeCapsReport(
  input: Uint8Array,
  maxPayload = DEFAULT_MAX_FRAME_PAYLOAD,
): CapsReport {
  const reader = new PayloadReader(input, maxPayload);
  const boardId = reader.string();
  const runtimeId = reader.string();
  const maxProgramBytes = reader.u32();
  const maxStackValues = reader.u8();
  const maxHandles = reader.u8();
  const supportsStoreProgram = reader.boolean();
  const capabilityCount = reader.uleb();
  if (capabilityCount > Math.floor(reader.remaining() / 6)) {
    throw new BoardVmError("PayloadLengthMismatch", "CAPS_REPORT descriptor count exceeds remaining payload");
  }
  const capabilities = new Array<CapabilityDescriptor>(capabilityCount);
  for (let index = 0; index < capabilityCount; index += 1) {
    capabilities[index] = readCapabilityDescriptor(reader);
  }
  reader.finish();
  return { boardId, runtimeId, maxProgramBytes, maxStackValues, maxHandles, supportsStoreProgram, capabilities };
}

export function encodeErrorPayload(
  value: ErrorPayload,
  maxPayload = DEFAULT_MAX_FRAME_PAYLOAD,
): Uint8Array {
  const max = requireFrameLimit(maxPayload);
  const fields = requireObjectFields(value, ["code", "requestId", "programId", "bytecodeOffset", "message"], "ERROR");
  const code = requireU16(fields.code, "error code");
  const requestId = requireU16(fields.requestId, "error requestId");
  const programId = requireU16(fields.programId, "error programId");
  const bytecodeOffset = requireU32(fields.bytecodeOffset, "error bytecodeOffset");
  const message = encodeString(fields.message, "error message", max);
  const size = 2 + 2 + 2 + 4 + encodedLengthPrefixSize(message.length) + message.length;
  if (size > max) throw new BoardVmError("PayloadTooLarge", "ERROR payload exceeds maxFramePayload");
  const out = new Uint8Array(size);
  writeU16LE(out, 0, code);
  writeU16LE(out, 2, requestId);
  writeU16LE(out, 4, programId);
  writeU32LE(out, 6, bytecodeOffset);
  writeBytes(out, 10, message);
  return out;
}

export function decodeErrorPayload(
  input: Uint8Array,
  maxPayload = DEFAULT_MAX_FRAME_PAYLOAD,
): ErrorPayload {
  const reader = new PayloadReader(input, maxPayload);
  const result = {
    code: reader.u16(),
    requestId: reader.u16(),
    programId: reader.u16(),
    bytecodeOffset: reader.u32(),
    message: reader.string(),
  };
  reader.finish();
  return result;
}

function readCapabilityDescriptor(reader: PayloadReader): CapabilityDescriptor {
  return {
    id: reader.u16(),
    version: reader.u8(),
    flags: reader.u16(),
    name: reader.string(),
  };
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

function ulebByteLength(value: number): number {
  if (value < 0x80) return 1;
  if (value < 0x4000) return 2;
  if (value < 0x20_0000) return 3;
  if (value < 0x1000_0000) return 4;
  return 5;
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

  boolean(): boolean {
    const value = this.u8();
    if (value > 1) throw new BoardVmError("InvalidBool", "boolean payload must be 0 or 1", value);
    return value === 1;
  }

  uleb(): number {
    const decoded = decodeUleb128(this.input, this.offset);
    this.offset += decoded.bytesRead;
    return decoded.value;
  }

  byteArray(): Uint8Array {
    const length = this.uleb();
    return this.read(length);
  }

  remaining(): number {
    return this.input.length - this.offset;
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
