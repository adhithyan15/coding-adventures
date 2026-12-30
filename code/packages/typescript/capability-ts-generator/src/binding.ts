/**
 * # A binding description is not an issued capability
 *
 * Re-admit the original requirement/catalog bytes, then compare this small
 * document's exact label and limits. No label resolves a resource; no caller
 * object can stand in for a trusted parent's private authority record. Those
 * checks belong to the later issuer and its independently checked assembly.
 */
import { admitReadRequirement } from "./catalog.js";
import { parseBindingBytes, type Json } from "./json.js";
import { refuse } from "./errors.js";

export interface SnapshotBindingData {
  readonly kind: "binding-data";
  readonly bindingFormat: "snapshot-read-binding-v1";
  readonly resourceLabel: string;
  readonly limits: Readonly<{ readBytes: number; reservedBytes: number; readAttempts: number }>;
  readonly canonicalManifest: string;
  readonly canonicalCatalog: string;
  readonly canonicalBinding: string;
  readonly authorization: "not-evaluated";
  readonly eligibility: "not-evaluated";
}

/** Called only on the bounded parser's owned data, never a caller object. */
function fields(value: Json, keys: readonly string[]): { [key: string]: Json } {
  if (value === null || typeof value !== "object" || Array.isArray(value)) refuse("binding");
  const found = Object.keys(value);
  if (found.length !== keys.length || !keys.every(key => Object.hasOwn(value, key))) refuse("binding");
  return value;
}

function positive(value: Json, cap: number): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 1 || value > cap) refuse("binding");
  return value;
}

/** Fixed metadata-only admission; nothing here can create a resource or grant. */
export function admitSnapshotReadBinding(manifestBytes: Uint8Array, catalogBytes: Uint8Array,
  bindingBytes: Uint8Array): SnapshotBindingData {
  if (arguments.length !== 3) refuse("input");
  const required = admitReadRequirement(manifestBytes, catalogBytes);
  const root = fields(parseBindingBytes(bindingBytes),
    ["schema", "version", "profile", "category", "actions", "resource", "limits"]);
  if (root.schema !== "snapshot-read-binding-v1" || root.version !== 1
      || root.profile !== "single-snapshot-read-v1" || root.category !== "fs"
      || !Array.isArray(root.actions) || root.actions.length !== 1 || root.actions[0] !== "read"
      || root.resource !== required.resourceLabel) refuse("binding");
  const limits = fields(root.limits, ["read_bytes", "reserved_bytes", "read_attempts"]);
  const readBytes = positive(limits.read_bytes, required.catalog.ceilings.readBytes);
  const reservedBytes = positive(limits.reserved_bytes, required.catalog.ceilings.reservedBytes);
  const readAttempts = positive(limits.read_attempts, required.catalog.ceilings.readAttempts);
  if (readBytes > reservedBytes) refuse("binding");

  // Build this exact closed object ourselves: input key order and JSON escape
  // spelling cannot change output order or invoke a user-defined toJSON hook.
  const canonicalBinding = JSON.stringify({
    schema: "snapshot-read-binding-v1", version: 1, profile: "single-snapshot-read-v1",
    category: "fs", actions: ["read"], resource: required.resourceLabel,
    limits: { read_bytes: readBytes, reserved_bytes: reservedBytes, read_attempts: readAttempts },
  }) + "\n";
  return Object.freeze({
    kind: "binding-data", bindingFormat: "snapshot-read-binding-v1", resourceLabel: required.resourceLabel,
    limits: Object.freeze({ readBytes, reservedBytes, readAttempts }),
    canonicalManifest: required.canonical, canonicalCatalog: required.catalog.canonical, canonicalBinding,
    authorization: "not-evaluated", eligibility: "not-evaluated",
  });
}

Object.freeze(admitSnapshotReadBinding);
