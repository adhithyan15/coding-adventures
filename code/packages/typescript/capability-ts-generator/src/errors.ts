/** Fixed diagnostics are independent of caller text and native exception data. */
export type DataErrorCode = "input" | "catalog" | "manifest" | "generated" | "drift" | "binding";

export class CapabilityDataError extends Error {
  constructor(readonly code: DataErrorCode) {
    super("capability data is unsupported");
    this.name = "CapabilityDataError";
    Object.freeze(this);
  }
}

export function refuse(code: DataErrorCode): never {
  throw new CapabilityDataError(code);
}

Object.freeze(CapabilityDataError.prototype);
Object.freeze(CapabilityDataError);
Object.freeze(refuse);
