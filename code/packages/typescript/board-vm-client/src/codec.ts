import { BoardVmError } from "./errors.js";
import {
  DEFAULT_MAX_FRAME_PAYLOAD,
  FRAME_CRC_BYTES,
  MAX_FRAME_PAYLOAD,
  MAX_U32,
  PROTOCOL_VERSION,
  RAW_HEADER_MAX_BYTES,
  assertUint8Array,
  copyUint8Array,
  requireByte,
  requireFrameLimit,
  requireInteger,
  requireObjectFields,
  requireU16,
  uint8ArrayLength,
} from "./validation.js";

const setDataViewUint8 = Function.prototype.call.bind(DataView.prototype.setUint8) as (
  view: DataView,
  byteOffset: number,
  value: number,
) => void;

export const FLAG_RESPONSE_REQUIRED = 0x01;
export const FLAG_IS_RESPONSE = 0x02;
export const FLAG_IS_ERROR_RESPONSE = 0x04;
export const FLAG_COMPRESSED_PAYLOAD = 0x08;
export const ALLOWED_V1_FLAGS = FLAG_RESPONSE_REQUIRED | FLAG_IS_RESPONSE | FLAG_IS_ERROR_RESPONSE;
export const MAX_RAW_FRAME_BYTES = RAW_HEADER_MAX_BYTES + MAX_FRAME_PAYLOAD + FRAME_CRC_BYTES;
export const MAX_WIRE_FRAME_BYTES = maxCobsEncodedLength(MAX_RAW_FRAME_BYTES) + 1;

export function maxWireFrameBytes(maxPayload: number): number {
  const limit = requireFrameLimit(maxPayload);
  return maxCobsEncodedLength(RAW_HEADER_MAX_BYTES + limit + FRAME_CRC_BYTES) + 1;
}

export interface Frame {
  readonly version: number;
  readonly flags: number;
  readonly messageType: number;
  readonly requestId: number;
  readonly payload: Uint8Array;
}

export function maxCobsEncodedLength(inputLength: number): number {
  if (!Number.isSafeInteger(inputLength) || inputLength < 0) {
    throw new BoardVmError("InvalidField", "inputLength must be a nonnegative safe integer");
  }
  const maximum = inputLength === 0
    ? 1
    : inputLength + Math.floor((inputLength - 1) / 254) + 1;
  if (!Number.isSafeInteger(maximum)) {
    throw new BoardVmError("InvalidField", "encoded COBS length exceeds the safe integer range");
  }
  return maximum;
}

export function encodeUleb128(value: number): Uint8Array {
  if (typeof value !== "number" || !Number.isInteger(value) || value < 0 || value > MAX_U32) {
    throw new BoardVmError("InvalidField", "ULEB128 value must be a u32 integer");
  }
  const out: number[] = [];
  let remaining = value;
  do {
    const low = remaining % 128;
    remaining = Math.floor(remaining / 128);
    out.push(low | (remaining === 0 ? 0 : 0x80));
  } while (remaining !== 0);
  return Uint8Array.from(out);
}

export interface DecodedUleb128 {
  readonly value: number;
  readonly bytesRead: number;
}

export function decodeUleb128(input: Uint8Array, offset = 0): DecodedUleb128 {
  assertUint8Array(input, "input");
  if (!Number.isSafeInteger(offset) || offset < 0 || offset > input.length) {
    throw new BoardVmError("InvalidField", "ULEB128 offset is outside the input");
  }
  let value = 0;
  for (let index = 0; index < 5; index += 1) {
    const at = offset + index;
    if (at >= input.length) throw new BoardVmError("TruncatedUleb", "truncated ULEB128 value");
    const byte = input[at]!;
    const chunk = byte & 0x7f;
    if (index === 4 && chunk > 0x0f) throw new BoardVmError("UlebOverflow", "ULEB128 exceeds u32");
    value += chunk * 2 ** (index * 7);
    if ((byte & 0x80) === 0) return { value, bytesRead: index + 1 };
  }
  throw new BoardVmError("UlebOverflow", "ULEB128 exceeds five bytes");
}

export function crc16CcittFalse(input: Uint8Array): number {
  assertUint8Array(input, "input");
  let crc = 0xffff;
  for (const byte of input) {
    crc ^= byte << 8;
    for (let bit = 0; bit < 8; bit += 1) {
      crc = (crc & 0x8000) !== 0 ? ((crc << 1) ^ 0x1021) & 0xffff : (crc << 1) & 0xffff;
    }
  }
  return crc;
}

export function cobsEncode(input: Uint8Array, maximum = maxCobsEncodedLength(MAX_RAW_FRAME_BYTES)): Uint8Array {
  assertUint8Array(input, "input");
  requireInteger(maximum, 0, maxCobsEncodedLength(MAX_RAW_FRAME_BYTES), "maximum");
  const inputLength = uint8ArrayLength(input);
  if (inputLength > MAX_RAW_FRAME_BYTES) throw new BoardVmError("PayloadTooLarge", "COBS input exceeds the maximum frame size");
  if (inputLength + 1 > maximum) throw new BoardVmError("PayloadTooLarge", "COBS input exceeds the configured bound");
  const snapshot = copyUint8Array(input, inputLength);
  const exactLength = cobsEncodedLength(snapshot);
  if (exactLength > maximum) throw new BoardVmError("PayloadTooLarge", "COBS input exceeds the configured bound");
  const out = new Uint8Array(exactLength);
  const outputView = new DataView(out.buffer, out.byteOffset, out.byteLength);
  let readIndex = 0;
  let writeIndex = 1;
  let codeIndex = 0;
  let code = 1;
  let endedWithFullBlock = false;
  while (readIndex < inputLength) {
    endedWithFullBlock = false;
    const byte = snapshot[readIndex]!;
    if (byte === 0) {
      setDataViewUint8(outputView, codeIndex, code);
      codeIndex = writeIndex;
      writeIndex += 1;
      code = 1;
      readIndex += 1;
    } else {
      out[writeIndex] = byte;
      writeIndex += 1;
      readIndex += 1;
      code += 1;
      if (code === 0xff) {
        setDataViewUint8(outputView, codeIndex, code);
        codeIndex = writeIndex;
        writeIndex += 1;
        code = 1;
        endedWithFullBlock = true;
      }
    }
  }
  if (!endedWithFullBlock) setDataViewUint8(outputView, codeIndex, code);
  const encodedLength = endedWithFullBlock ? writeIndex - 1 : writeIndex;
  if (encodedLength > maximum) throw new BoardVmError("PayloadTooLarge", "COBS input exceeds the configured bound");
  return out.slice(0, encodedLength);
}

function cobsEncodedLength(input: Uint8Array): number {
  let length = 1;
  let nonzeroRun = 0;
  for (let index = 0; index < input.length; index += 1) {
    if (input[index] === 0) {
      length += 1;
      nonzeroRun = 0;
    } else {
      length += 1;
      nonzeroRun += 1;
      if (nonzeroRun === 254 && index + 1 < input.length) {
        length += 1;
        nonzeroRun = 0;
      }
    }
  }
  return length;
}

export function cobsDecode(input: Uint8Array, maximum = MAX_RAW_FRAME_BYTES): Uint8Array {
  assertUint8Array(input, "input");
  requireInteger(maximum, 0, MAX_RAW_FRAME_BYTES, "maximum");
  const inputLength = uint8ArrayLength(input);
  if (inputLength === 0) throw new BoardVmError("InputTooShort", "empty COBS frame");
  if (inputLength > maxCobsEncodedLength(maximum)) {
    throw new BoardVmError("PayloadTooLarge", "COBS frame exceeds the configured bound");
  }
  const encoded = copyUint8Array(input, inputLength);
  const out = new Uint8Array(Math.min(maximum, inputLength));
  let readIndex = 0;
  let writeIndex = 0;
  while (readIndex < inputLength) {
    const code = encoded[readIndex]!;
    if (code === 0) throw new BoardVmError("InvalidCobs", "COBS code byte cannot be zero");
    readIndex += 1;
    const blockLength = code - 1;
    if (readIndex + blockLength > inputLength) {
      throw new BoardVmError("InvalidCobs", "COBS block extends beyond the encoded frame");
    }
    if (writeIndex + blockLength > maximum) {
      throw new BoardVmError("PayloadTooLarge", "decoded COBS frame exceeds the configured bound");
    }
    for (let i = 0; i < blockLength; i += 1) {
      const byte = encoded[readIndex + i]!;
      if (byte === 0) throw new BoardVmError("InvalidCobs", "COBS data bytes cannot be zero");
      out[writeIndex++] = byte;
    }
    readIndex += blockLength;
    if (code !== 0xff && readIndex < inputLength) {
      if (writeIndex >= maximum) throw new BoardVmError("PayloadTooLarge", "decoded COBS frame exceeds the configured bound");
      out[writeIndex++] = 0;
    }
  }
  return out.slice(0, writeIndex);
}

export function encodeRawFrame(frame: Omit<Frame, "version">, maxPayload = DEFAULT_MAX_FRAME_PAYLOAD): Uint8Array {
  const limit = requireFrameLimit(maxPayload);
  const fields = requireObjectFields(frame, ["flags", "messageType", "requestId", "payload"], "frame");
  const flags = requireByte(fields.flags, "flags");
  validateFlags(flags);
  const messageType = requireByte(fields.messageType, "messageType");
  const requestId = requireU16(fields.requestId, "requestId");
  assertUint8Array(fields.payload, "payload");
  const payloadLength = uint8ArrayLength(fields.payload);
  if (payloadLength > limit) throw new BoardVmError("PayloadTooLarge", "payload exceeds maxFramePayload");
  const payload = copyUint8Array(fields.payload, payloadLength);
  const length = encodeUleb128(payloadLength);
  const raw = new Uint8Array(5 + length.length + payloadLength + FRAME_CRC_BYTES);
  raw[0] = PROTOCOL_VERSION;
  raw[1] = flags;
  raw[2] = messageType;
  writeU16LE(raw, 3, requestId);
  raw.set(length, 5);
  raw.set(payload, 5 + length.length);
  writeU16LE(raw, raw.length - FRAME_CRC_BYTES, crc16CcittFalse(raw.subarray(0, raw.length - FRAME_CRC_BYTES)));
  return raw;
}

export function decodeRawFrame(input: Uint8Array, maxPayload = DEFAULT_MAX_FRAME_PAYLOAD): Frame {
  const limit = requireFrameLimit(maxPayload);
  assertUint8Array(input, "input");
  const inputLength = uint8ArrayLength(input);
  if (inputLength < 8) throw new BoardVmError("InputTooShort", "raw frame is shorter than its header and CRC");
  if (inputLength > 5 + 5 + limit + FRAME_CRC_BYTES) {
    throw new BoardVmError("PayloadTooLarge", "raw frame exceeds maxFramePayload");
  }
  const raw = copyUint8Array(input, inputLength);
  const crcOffset = raw.length - FRAME_CRC_BYTES;
  const expectedCrc = readU16LE(raw, crcOffset);
  const actualCrc = crc16CcittFalse(raw.subarray(0, crcOffset));
  if (expectedCrc !== actualCrc) throw new BoardVmError("BadCrc", "raw frame CRC does not match");
  const version = raw[0]!;
  if (version !== PROTOCOL_VERSION) throw new BoardVmError("UnsupportedVersion", `unsupported protocol version ${version}`, version);
  const flags = raw[1]!;
  validateFlags(flags);
  const messageType = raw[2]!;
  const requestId = readU16LE(raw, 3);
  const length = decodeUleb128(raw.subarray(5, crcOffset), 0);
  if (length.value > limit) {
    throw new BoardVmError("PayloadTooLarge", "declared payload exceeds maxFramePayload");
  }
  const payloadOffset = 5 + length.bytesRead;
  if (crcOffset - payloadOffset !== length.value) {
    throw new BoardVmError("PayloadLengthMismatch", "declared payload length does not match frame bytes");
  }
  return {
    version,
    flags,
    messageType,
    requestId,
    payload: raw.slice(payloadOffset, crcOffset),
  };
}

export function encodeWireFrame(rawFrame: Uint8Array, maxPayload = DEFAULT_MAX_FRAME_PAYLOAD): Uint8Array {
  const limit = requireFrameLimit(maxPayload);
  const rawLimit = 5 + 5 + limit + FRAME_CRC_BYTES;
  assertUint8Array(rawFrame, "rawFrame");
  const rawLength = uint8ArrayLength(rawFrame);
  if (rawLength > rawLimit) throw new BoardVmError("PayloadTooLarge", "raw frame exceeds maxFramePayload");
  const rawSnapshot = copyUint8Array(rawFrame, rawLength);
  const encoded = cobsEncode(rawSnapshot, maxCobsEncodedLength(rawLimit));
  const wire = new Uint8Array(encoded.length + 1);
  wire.set(encoded);
  wire[wire.length - 1] = 0;
  return wire;
}

export function decodeWireFrame(wireFrame: Uint8Array, maxPayload = DEFAULT_MAX_FRAME_PAYLOAD): Uint8Array {
  const limit = requireFrameLimit(maxPayload);
  const rawLimit = 5 + 5 + limit + FRAME_CRC_BYTES;
  const wireLimit = maxCobsEncodedLength(rawLimit) + 1;
  assertUint8Array(wireFrame, "wireFrame");
  const wireLength = uint8ArrayLength(wireFrame);
  if (wireLength === 0) throw new BoardVmError("InputTooShort", "empty wire frame");
  if (wireLength > wireLimit) throw new BoardVmError("PayloadTooLarge", "wire frame exceeds maxFramePayload");
  const snapshot = copyUint8Array(wireFrame, wireLength);
  if (snapshot[wireLength - 1] !== 0) throw new BoardVmError("MissingTerminator", "wire frame lacks terminator");
  return cobsDecode(snapshot.subarray(0, wireLength - 1), rawLimit);
}

export function encodeFrame(frame: Omit<Frame, "version">, maxPayload = DEFAULT_MAX_FRAME_PAYLOAD): Uint8Array {
  return encodeWireFrame(encodeRawFrame(frame, maxPayload), maxPayload);
}

export function decodeFrame(wireFrame: Uint8Array, maxPayload = DEFAULT_MAX_FRAME_PAYLOAD): Frame {
  return decodeRawFrame(decodeWireFrame(wireFrame, maxPayload), maxPayload);
}

function validateFlags(flags: number): void {
  if ((flags & ~ALLOWED_V1_FLAGS) !== 0) {
    throw new BoardVmError("ReservedFlags", `reserved or unsupported flags ${flags}`, flags);
  }
}

function writeU16LE(out: Uint8Array, offset: number, value: number): void {
  out[offset] = value & 0xff;
  out[offset + 1] = (value >>> 8) & 0xff;
}

function readU16LE(input: Uint8Array, offset: number): number {
  return input[offset]! | (input[offset + 1]! << 8);
}
