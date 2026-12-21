/** Construction errors never expose resource labels, callback errors or paths. */
export type RegistryErrorCode = "InvalidRequest" | "Denied" | "BudgetExceeded" | "Io";
export class SnapshotRegistryError extends Error {
  constructor(readonly code: RegistryErrorCode) {
    super("snapshot registry input is unsupported");
    this.name = "SnapshotRegistryError";
    Object.freeze(this);
  }
}
export function refuse(code: RegistryErrorCode): never { throw new SnapshotRegistryError(code); }
Object.freeze(SnapshotRegistryError.prototype);
Object.freeze(SnapshotRegistryError);
Object.freeze(refuse);
