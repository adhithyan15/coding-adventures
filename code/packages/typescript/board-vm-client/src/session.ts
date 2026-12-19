import { BoardVmError, BoardVmRemoteError } from "./errors.js";
import {
  decodeFrame,
  encodeFrame,
  FLAG_IS_ERROR_RESPONSE,
  FLAG_IS_RESPONSE,
  FLAG_RESPONSE_REQUIRED,
  maxWireFrameBytes,
  type Frame,
} from "./codec.js";
import { decodeCapsReport, decodeErrorPayload, decodeHelloAck, decodePong, encodeHello, encodePing, type CapsReport, type HelloAck } from "./payload.js";
import { ByteTransport, connectTcp, type TcpTarget } from "./transport.js";
import {
  DEFAULT_MAX_FRAME_PAYLOAD,
  MAX_U16,
  PROTOCOL_VERSION,
  requireInteger,
  requireObjectFields,
  requireSessionFrameLimit,
  requireString,
  requireU32,
  isUint8Array,
  uint8ArrayLength,
  copyUint8Array,
} from "./validation.js";

export const MESSAGE_HELLO = 0x01;
export const MESSAGE_HELLO_ACK = 0x02;
export const MESSAGE_PING = 0x14;
export const MESSAGE_PONG = 0x15;
export const MESSAGE_CAPS_QUERY = 0x03;
export const MESSAGE_CAPS_REPORT = 0x04;
export const MESSAGE_ERROR = 0x13;

export interface SessionOptions {
  readonly hostName: string;
  readonly hostNonce: number;
  readonly requestTimeoutMs?: number;
  readonly maxFramePayload?: number;
}

export interface TcpSessionOptions extends SessionOptions, TcpTarget {}

export class BoardVmSession {
  private nextId = 1;
  private requestPending = false;
  private closed = false;
  private connected = false;
  private closeTask: Promise<void> | undefined;
  private negotiatedMaxPayload: number;
  private board: HelloAck | undefined;
  private caps: CapsReport | undefined;

  private constructor(
    private readonly transport: ByteTransport,
    private readonly hostName: string,
    private readonly hostNonce: number,
    private readonly timeoutMs: number,
    private readonly localMaxPayload: number,
  ) {
    this.negotiatedMaxPayload = localMaxPayload;
  }

  static async connect(transport: ByteTransport, options: SessionOptions): Promise<BoardVmSession> {
    if (transport === null || typeof transport !== "object" ||
      typeof transport.write !== "function" || typeof transport.read !== "function" ||
      typeof transport.close !== "function") {
      throw new BoardVmError("InvalidField", "transport must implement write, read, and close");
    }
    const validated = validateSessionOptions(options);
    const session = new BoardVmSession(transport, validated.hostName, validated.hostNonce, validated.timeoutMs, validated.maxPayload);
    try {
      await session.handshake();
      return session;
    } catch (error) {
      session.closeQuietly();
      throw error;
    }
  }

  static async connectTcp(options: TcpSessionOptions): Promise<BoardVmSession> {
    const fields = requireObjectFields(
      options,
      ["host", "port", "hostName", "hostNonce"],
      "TCP session options",
      ["host", "port", "connectTimeoutMs", "maxQueuedBytes", "hostName", "hostNonce", "requestTimeoutMs", "maxFramePayload"],
    );
    const sessionOptions = validateSessionOptions({
      hostName: fields.hostName as string,
      hostNonce: fields.hostNonce as number,
      requestTimeoutMs: fields.requestTimeoutMs as number | undefined,
      maxFramePayload: fields.maxFramePayload as number | undefined,
    });
    const transport = await connectTcp({
      host: fields.host as string,
      port: fields.port as number,
      connectTimeoutMs: fields.connectTimeoutMs as number | undefined,
      maxQueuedBytes: fields.maxQueuedBytes as number | undefined,
    });
    try {
      return await BoardVmSession.connect(transport, {
        hostName: sessionOptions.hostName,
        hostNonce: sessionOptions.hostNonce,
        requestTimeoutMs: sessionOptions.timeoutMs,
        maxFramePayload: sessionOptions.maxPayload,
      });
    } catch (error) {
      await transport.close().catch(() => undefined);
      throw error;
    }
  }

  get descriptor(): HelloAck {
    this.assertConnected();
    return this.board!;
  }

  get maxFramePayload(): number {
    return this.negotiatedMaxPayload;
  }

  get capabilitiesSnapshot(): CapsReport | undefined {
    return this.caps;
  }

  async queryCapabilities(): Promise<CapsReport> {
    this.assertConnected();
    const result = await this.exchange(MESSAGE_CAPS_QUERY, new Uint8Array(), MESSAGE_CAPS_REPORT, (response) => {
      const report = freezeCapsReport(decodeCapsReport(response.payload, this.negotiatedMaxPayload));
      if (this.closed) throw new BoardVmError("SessionClosed", "session closed before CAPS_REPORT publication");
      this.caps = report;
      return { kind: "report" as const, report };
    }, true, () => { this.caps = undefined; });
    if (result.kind === "remote-error") throw result.error;
    return result.report;
  }

  async ping(nonce: number): Promise<{ readonly nonce: number }> {
    this.assertConnected();
    const payload = encodePing({ nonce }, this.negotiatedMaxPayload);
    return this.exchange(MESSAGE_PING, payload, MESSAGE_PONG, (response) => {
      const pong = decodePong(response.payload, this.negotiatedMaxPayload);
      if (pong.nonce !== nonce) throw new BoardVmError("UnexpectedResponse", "PONG nonce does not match the request");
      return pong;
    });
  }

  async close(): Promise<void> {
    if (this.closeTask) return this.closeTask;
    this.closed = true;
    this.connected = false;
    this.caps = undefined;
    this.closeTask = this.transport.close();
    return this.closeTask;
  }

  private async handshake(): Promise<void> {
    const payload = encodeHello(
      { minVersion: PROTOCOL_VERSION, maxVersion: PROTOCOL_VERSION, hostName: this.hostName, hostNonce: this.hostNonce },
      this.localMaxPayload,
    );
    await this.exchange(MESSAGE_HELLO, payload, MESSAGE_HELLO_ACK, (response) => {
      const ack = decodeHelloAck(response.payload, this.localMaxPayload);
      if (ack.selectedVersion !== PROTOCOL_VERSION || ack.hostNonce !== this.hostNonce || ack.maxFramePayload === 0) {
        throw new BoardVmError("UnexpectedResponse", "HELLO_ACK selected invalid version, nonce, or frame limit");
      }
      this.negotiatedMaxPayload = Math.min(ack.maxFramePayload, this.localMaxPayload);
      this.board = ack;
      this.connected = true;
    });
  }

  private exchange<T>(messageType: number, payload: Uint8Array, expectedType: number, validateResponse: (response: Frame) => T): Promise<T>;
  private exchange<T>(messageType: number, payload: Uint8Array, expectedType: number, validateResponse: (response: Frame) => T, acceptCapsError: true, onAcquired?: () => void): Promise<T | RemoteErrorResult>;
  private async exchange<T>(
    messageType: number,
    payload: Uint8Array,
    expectedType: number,
    validateResponse: (response: Frame) => T,
    acceptCapsError = false,
    onAcquired?: () => void,
  ): Promise<T | RemoteErrorResult> {
    if (this.closed) throw new BoardVmError("SessionClosed", "session is closed");
    if (this.requestPending) throw new BoardVmError("RequestInFlight", "only one request may be active");
    this.requestPending = true;
    onAcquired?.();
    const requestId = this.allocateRequestId();
    try {
      const operation = (async () => {
        const wire = encodeFrame({
          flags: FLAG_RESPONSE_REQUIRED,
          messageType,
          requestId,
          payload,
        }, this.negotiatedMaxPayload);
        await this.transport.write(wire);
        const response = await this.readFrame();
        if (response.requestId !== requestId) {
          throw new BoardVmError("UnexpectedResponse", "response ID does not match the request");
        }
        if (acceptCapsError && response.flags === (FLAG_IS_RESPONSE | FLAG_IS_ERROR_RESPONSE) && response.messageType === MESSAGE_ERROR) {
          const remote = decodeErrorPayload(response.payload, this.negotiatedMaxPayload);
          if (remote.requestId !== requestId) throw new BoardVmError("UnexpectedResponse", "ERROR payload request ID does not match the request");
          return { kind: "remote-error" as const, error: new BoardVmRemoteError(remote.code, errorCodeName(remote.code), remote.requestId, remote.programId, remote.bytecodeOffset, remote.message) };
        }
        if (response.flags !== FLAG_IS_RESPONSE) {
          throw new BoardVmError("UnexpectedResponse", "response flags do not match the success response form");
        }
        if (response.messageType !== expectedType) {
          throw new BoardVmError("UnexpectedResponse", "response type does not match the request");
        }
        return validateResponse(response);
      })();
      const response = await this.withDeadline(operation);
      return response;
    } catch (error) {
      this.closeQuietly();
      throw error;
    } finally {
      this.requestPending = false;
    }
  }

  private allocateRequestId(): number {
    const id = this.nextId;
    this.nextId = id >= MAX_U16 ? 1 : id + 1;
    return id;
  }

  private async withDeadline<T>(operation: Promise<T>): Promise<T> {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const deadline = new Promise<never>((_resolve, reject) => {
      timer = setTimeout(() => reject(new BoardVmError("RequestTimeout", "Board VM request timed out")), this.timeoutMs);
    });
    try {
      return await Promise.race([operation, deadline]);
    } finally {
      if (timer !== undefined) clearTimeout(timer);
    }
  }

  private async readFrame() {
    const encoded = new Uint8Array(maxWireFrameBytes(this.negotiatedMaxPayload));
    let length = 0;
    for (;;) {
      const chunk = await this.transport.read();
      if (chunk === null) throw new BoardVmError("InputTooShort", "transport reached EOF before a complete frame");
      if (!isUint8Array(chunk)) {
        throw new BoardVmError("TransportFailure", "transport returned an empty or invalid byte chunk");
      }
      const chunkLength = uint8ArrayLength(chunk);
      if (chunkLength === 0) {
        throw new BoardVmError("TransportFailure", "transport returned an empty or invalid byte chunk");
      }
      if (chunkLength > encoded.length) throw new BoardVmError("PayloadTooLarge", "transport chunk exceeds maximum frame size");
      const snapshot = copyUint8Array(chunk, chunkLength);
      for (let index = 0; index < chunkLength; index += 1) {
        const byte = snapshot[index]!;
        if (byte === 0) {
          if (length === 0) throw new BoardVmError("InputTooShort", "empty wire frame received");
          if (index !== chunkLength - 1) {
            throw new BoardVmError("UnexpectedResponse", "unexpected extra frame bytes arrived without a pending request");
          }
          const wireFrame = new Uint8Array(length + 1);
          wireFrame.set(encoded.subarray(0, length));
          wireFrame[length] = 0;
          return decodeFrame(wireFrame, this.negotiatedMaxPayload);
        }
        if (length === encoded.length - 1) throw new BoardVmError("PayloadTooLarge", "unterminated frame exceeds maximum wire size");
        encoded[length++] = byte;
      }
    }
  }

  private closeQuietly(): void {
    try {
      // A custom transport must release pending I/O, but the request deadline
      // must not depend on its close promise settling.
      void this.close().catch(() => undefined);
    } catch {
      // Keep the protocol or timeout error as the observable failure.
    }
  }

  private assertConnected(): void {
    if (this.closed) throw new BoardVmError("SessionClosed", "session is closed");
    if (!this.connected) throw new BoardVmError("SessionClosed", "session has not completed HELLO");
  }
}

function validateSessionOptions(options: SessionOptions): {
  hostName: string;
  hostNonce: number;
  timeoutMs: number;
  maxPayload: number;
} {
  const fields = requireObjectFields(
    options,
    ["hostName", "hostNonce"],
    "session options",
    ["hostName", "hostNonce", "requestTimeoutMs", "maxFramePayload"],
  );
  const maxPayload = requireSessionFrameLimit(
    fields.maxFramePayload === undefined ? DEFAULT_MAX_FRAME_PAYLOAD : fields.maxFramePayload,
  );
  if (typeof fields.hostName !== "string") throw new BoardVmError("InvalidField", "hostName must be a string");
  if (fields.hostName.length > maxPayload - 7) {
    throw new BoardVmError("PayloadTooLarge", "HELLO hostName cannot fit in maxFramePayload");
  }
  const hostName = requireString(fields.hostName, "hostName");
  const hostNonce = requireU32(fields.hostNonce, "hostNonce");
  // Preflight the complete typed payload, including its ULEB length prefix and
  // fixed fields, before an explicit TCP target is ever opened.
  encodeHello({
    minVersion: PROTOCOL_VERSION,
    maxVersion: PROTOCOL_VERSION,
    hostName,
    hostNonce,
  }, maxPayload);
  return {
    hostName,
    hostNonce,
    timeoutMs: requireInteger(
      fields.requestTimeoutMs === undefined ? 1000 : fields.requestTimeoutMs,
      1,
      60_000,
      "requestTimeoutMs",
    ),
    maxPayload,
  };
}

interface RemoteErrorResult { readonly kind: "remote-error"; readonly error: BoardVmRemoteError }

function freezeCapsReport(report: CapsReport): CapsReport {
  const capabilities = Object.freeze(report.capabilities.map((item) => Object.freeze({
    id: item.id, version: item.version, flags: item.flags, name: item.name,
  })));
  return Object.freeze({ ...report, capabilities });
}

function errorCodeName(code: number): string {
  const names: Readonly<Record<number, string>> = {
    0x0001: "InvalidFrame", 0x0002: "UnsupportedVersion", 0x0003: "UnsupportedMessage",
    0x0004: "PayloadTooLarge", 0x0005: "BadCrc", 0x0100: "UnsupportedCapability",
    0x0101: "ResourceBusy", 0x0102: "HandleNotFound", 0x0200: "InvalidProgram",
    0x0201: "InvalidBytecode", 0x0202: "StackOverflow", 0x0203: "StackUnderflow",
    0x0204: "BudgetExceeded", 0x0300: "StorageUnavailable", 0x0301: "StorageFull",
    0x0400: "BoardFault",
  };
  return names[code] ?? "UnknownError";
}
