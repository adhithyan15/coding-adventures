import { createConnection, type Socket } from "node:net";
import { BoardVmError } from "./errors.js";
import { isUint8Array, requireInteger, requireObjectFields, requireString } from "./validation.js";

export interface ByteTransport {
  write(bytes: Uint8Array): Promise<void>;
  read(): Promise<Uint8Array | null>;
  close(): Promise<void>;
}

export interface TcpTarget {
  readonly host: string;
  readonly port: number;
  readonly connectTimeoutMs?: number;
  readonly maxQueuedBytes?: number;
}

export async function connectTcp(target: TcpTarget): Promise<ByteTransport> {
  const fields = requireObjectFields(target, ["host", "port"], "TCP target", ["host", "port", "connectTimeoutMs", "maxQueuedBytes"]);
  if (typeof fields.host !== "string") throw new BoardVmError("InvalidField", "host must be a string");
  if (fields.host.length === 0 || fields.host.length > 253) {
    throw new BoardVmError("InvalidField", "host must be an explicit DNS name or IP address without whitespace or path syntax");
  }
  const host = requireString(fields.host, "host");
  if (/[\u0000-\u0020/\\]/u.test(host)) {
    throw new BoardVmError("InvalidField", "host must be an explicit DNS name or IP address without whitespace or path syntax");
  }
  const port = requireInteger(fields.port, 1, 65535, "port");
  const connectTimeoutMs = requireInteger(
    fields.connectTimeoutMs === undefined ? 1500 : fields.connectTimeoutMs,
    1,
    60_000,
    "connectTimeoutMs",
  );
  const maxQueuedBytes = requireInteger(
    fields.maxQueuedBytes === undefined ? 8192 : fields.maxQueuedBytes,
    1,
    1_048_576,
    "maxQueuedBytes",
  );

  const socket = createConnection({ host, port });
  socket.setNoDelay(true);
  try {
    await waitForConnect(socket, connectTimeoutMs);
  } catch (cause) {
    socket.destroy();
    throw cause;
  }
  return new TcpSocketTransport(socket, maxQueuedBytes);
}

function waitForConnect(socket: Socket, timeoutMs: number): Promise<void> {
  return new Promise((resolve, reject) => {
    let settled = false;
    const finish = (error?: Error): void => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      socket.off("connect", onConnect);
      socket.off("error", onError);
      socket.off("close", onClose);
      if (error instanceof BoardVmError && error.code === "RequestTimeout") reject(error);
      else if (error) reject(new BoardVmError("TransportFailure", "TCP connection failed", undefined, { cause: error }));
      else resolve();
    };
    const onConnect = (): void => finish();
    const onError = (error: Error): void => finish(error);
    const onClose = (): void => finish(new Error("TCP socket closed before connect"));
    const timer = setTimeout(() => finish(new BoardVmError("RequestTimeout", "TCP connect timed out")), timeoutMs);
    socket.once("connect", onConnect);
    socket.once("error", onError);
    socket.once("close", onClose);
  });
}

class TcpSocketTransport implements ByteTransport {
  private chunks: Uint8Array[] = [];
  private queuedBytes = 0;
  private pendingRead: { resolve: (value: Uint8Array | null) => void; reject: (error: Error) => void } | undefined;
  private ended = false;
  private closed = false;
  private terminalError: Error | undefined;

  constructor(private readonly socket: Socket, private readonly maxQueuedBytes: number) {
    socket.on("data", (chunk: Buffer) => this.onData(chunk));
    socket.on("end", () => this.onEnd());
    socket.on("error", (error: Error) => this.onError(error));
    socket.on("close", () => this.onClose());
  }

  write(bytes: Uint8Array): Promise<void> {
    if (this.closed || this.ended || this.terminalError) return Promise.reject(this.unavailableError());
    if (!isUint8Array(bytes)) return Promise.reject(new BoardVmError("InvalidField", "transport write expects Uint8Array"));
    return new Promise((resolve, reject) => {
      this.socket.write(bytes, (error?: Error | null) => {
        if (error) reject(new BoardVmError("TransportFailure", "TCP write failed", undefined, { cause: error }));
        else resolve();
      });
    });
  }

  read(): Promise<Uint8Array | null> {
    if (this.terminalError) return Promise.reject(this.unavailableError());
    if (this.chunks.length > 0) {
      const chunk = this.chunks.shift()!;
      this.queuedBytes -= chunk.length;
      return Promise.resolve(chunk);
    }
    if (this.ended || this.closed) return Promise.resolve(null);
    if (this.pendingRead) return Promise.reject(new BoardVmError("RequestInFlight", "transport already has a pending read"));
    return new Promise((resolve, reject) => {
      this.pendingRead = { resolve, reject };
    });
  }

  async close(): Promise<void> {
    if (this.closed) return;
    this.closed = true;
    this.chunks = [];
    this.queuedBytes = 0;
    this.pendingRead?.resolve(null);
    this.pendingRead = undefined;
    if (this.socket.destroyed) return;
    await new Promise<void>((resolve) => {
      this.socket.once("close", () => resolve());
      this.socket.destroy();
    });
  }

  private onData(chunk: Buffer): void {
    if (this.closed || this.ended || this.terminalError) return;
    if (chunk.length === 0) return;
    if (chunk.length > this.maxQueuedBytes || this.queuedBytes + chunk.length > this.maxQueuedBytes) {
      this.terminalError = new BoardVmError("PayloadTooLarge", "TCP receive queue exceeds its configured bound");
      this.pendingRead?.reject(this.terminalError);
      this.pendingRead = undefined;
      this.socket.destroy();
      return;
    }
    const owned = new Uint8Array(chunk.length);
    owned.set(chunk);
    if (this.pendingRead) {
      const pending = this.pendingRead;
      this.pendingRead = undefined;
      pending.resolve(owned);
    } else {
      this.chunks.push(owned);
      this.queuedBytes += owned.length;
    }
  }

  private onEnd(): void {
    this.ended = true;
    if (this.pendingRead && this.chunks.length === 0) {
      this.pendingRead.resolve(null);
      this.pendingRead = undefined;
    }
  }

  private onError(error: Error): void {
    if (this.closed) return;
    this.terminalError = new BoardVmError("TransportFailure", "TCP transport failed", undefined, { cause: error });
    this.pendingRead?.reject(this.terminalError);
    this.pendingRead = undefined;
  }

  private onClose(): void {
    if (!this.closed && !this.ended && !this.terminalError) this.ended = true;
    if (this.pendingRead) {
      if (this.terminalError) this.pendingRead.reject(this.terminalError);
      else this.pendingRead.resolve(null);
      this.pendingRead = undefined;
    }
  }

  private unavailableError(): Error {
    return this.terminalError ?? new BoardVmError("SessionClosed", "TCP transport is closed");
  }
}
