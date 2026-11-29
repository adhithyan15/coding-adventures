export type ProtocolErrorCode =
  | "OutputTooSmall"
  | "InputTooShort"
  | "MissingTerminator"
  | "InvalidCobs"
  | "TruncatedUleb"
  | "UlebOverflow"
  | "PayloadTooLarge"
  | "PayloadLengthMismatch"
  | "BadCrc"
  | "UnsupportedVersion"
  | "ReservedFlags"
  | "UnsupportedValue"
  | "InvalidBool"
  | "InvalidUtf8"
  | "TrailingBytes"
  | "InvalidField"
  | "UnexpectedResponse"
  | "RequestInFlight"
  | "SessionClosed"
  | "TransportFailure"
  | "RequestTimeout";

export class BoardVmError extends Error {
  constructor(
    readonly code: ProtocolErrorCode,
    message: string,
    readonly detail?: number,
    options?: ErrorOptions,
  ) {
    super(message, options);
    this.name = "BoardVmError";
  }
}

