/** Catalog/binding DATA and partial type artifacts; no authority or provider. */
export { CapabilityDataError, decodeOperationCatalog, admitReadRequirement } from "./catalog.js";
export type { DataErrorCode, OperationCatalog, ReadRequirement } from "./catalog.js";
export { emitSnapshotReadTypes, requireSnapshotReadTypes } from "./types.js";
export type { SnapshotTypeArtifacts } from "./types.js";
export { admitSnapshotReadBinding } from "./binding.js";
export type { SnapshotBindingData } from "./binding.js";
