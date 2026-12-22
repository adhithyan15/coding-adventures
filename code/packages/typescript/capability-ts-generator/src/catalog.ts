/**
 * # Read requirements are data, not authority
 *
 * D21c is the first small piece of D21a's generator lane. It understands one
 * explicitly named snapshot profile, and a strict subset of schema-v1
 * requirements. No function emits executable bindings, mints a handle, opens a
 * resource, invokes a backend or evaluates eligibility. Unsupported inputs are
 * refusals; extending a catalog cannot quietly introduce new operations.
 */
import { CapabilityDataError, refuse, type DataErrorCode } from "./errors.js";
import { canonical, parseBytes, type Json } from "./json.js";
export { CapabilityDataError };
export type { DataErrorCode };

export interface OperationCatalog {
  readonly profile: "single-snapshot-read-v1";
  readonly methods: readonly ["read", "close"];
  readonly ceilings: Readonly<{ readBytes: number; reservedBytes: number; readAttempts: number }>;
  readonly canonical: string;
  readonly authorization: "not-evaluated";
  readonly eligibility: "not-evaluated";
}

export interface ReadRequirement {
  readonly packageName: string;
  readonly resourceLabel: string;
  readonly catalog: OperationCatalog;
  readonly canonical: string;
  readonly authorization: "not-evaluated";
  readonly eligibility: "not-evaluated";
}

function fields(value: Json, keys: readonly string[], code: DataErrorCode): { [key: string]: Json } {
  if (value === null || typeof value !== "object" || Array.isArray(value)) refuse(code);
  const found = Object.keys(value);
  if (found.length !== keys.length || !found.every(key => keys.includes(key))) refuse(code);
  return value;
}

function positive(value: Json, cap: number): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 1 || value > cap) refuse("catalog");
  return value;
}

/** Admit only fixed semantics and bounded ceilings; a valid catalog is not trusted origin. */
export function decodeOperationCatalog(bytes: Uint8Array): OperationCatalog {
  if (arguments.length !== 1) refuse("input");
  const value = parseBytes(bytes);
  const root = fields(value, ["schema", "version", "profiles"], "catalog");
  if (root.schema !== "capability-operations-v1" || root.version !== 1 || !Array.isArray(root.profiles)
      || root.profiles.length !== 1) refuse("catalog");
  const row = fields(root.profiles[0], ["id", "category", "action", "methods", "target_form", "semantics", "ceilings"], "catalog");
  if (row.id !== "single-snapshot-read-v1" || row.category !== "fs" || row.action !== "read"
      || row.target_form !== "single-resource-label-v1" || row.semantics !== "snapshot-sequential-reservation-v1"
      || !Array.isArray(row.methods) || row.methods.length !== 2 || row.methods[0] !== "read" || row.methods[1] !== "close") refuse("catalog");
  const ceilings = fields(row.ceilings, ["read_bytes", "reserved_bytes", "read_attempts"], "catalog");
  const readBytes = positive(ceilings.read_bytes, 65536);
  const reservedBytes = positive(ceilings.reserved_bytes, 8388608);
  const readAttempts = positive(ceilings.read_attempts, 4096);
  if (readBytes > reservedBytes) refuse("catalog");
  return Object.freeze({
    profile: "single-snapshot-read-v1", methods: Object.freeze(["read", "close"] as const),
    ceilings: Object.freeze({ readBytes, reservedBytes, readAttempts }), canonical: canonical(value),
    authorization: "not-evaluated", eligibility: "not-evaluated",
  });
}

const PACKAGE = /^(?:c|cpp|csharp|dart|elixir|fsharp|go|haskell|java|kotlin|lua|ocaml|perl|python|ruby|rust|starlark|swift|typescript|wasm)\/[a-z0-9][a-z0-9_-]*$/;
const SCHEMA = "https://raw.githubusercontent.com/adhithyan15/coding-adventures/main/code/specs/schemas/required_capabilities.schema.json";

function justification(value: Json): void {
  if (typeof value !== "string") refuse("manifest");
  const count = Array.from(value).length;
  if (count < 10 || count > 1024) refuse("manifest");
}

/** Decode both inputs anew: an arbitrary caller object cannot impersonate admitted catalog data. */
export function admitReadRequirement(manifestBytes: Uint8Array, catalogBytes: Uint8Array): ReadRequirement {
  if (arguments.length !== 2) refuse("input");
  const catalog = decodeOperationCatalog(catalogBytes);
  const value = parseBytes(manifestBytes);
  if (value === null || typeof value !== "object" || Array.isArray(value)) refuse("manifest");
  const required = ["version", "package", "capabilities", "justification"];
  const optional = ["$schema", "banned_construct_exceptions"];
  const found = Object.keys(value);
  if (!required.every(key => Object.hasOwn(value, key)) || !found.every(key => required.includes(key) || optional.includes(key))) refuse("manifest");
  if (value.version !== 1 || typeof value.package !== "string" || value.package.length > 128 || !PACKAGE.test(value.package)) refuse("manifest");
  justification(value.justification);
  if (Object.hasOwn(value, "$schema") && value.$schema !== SCHEMA) refuse("manifest");
  if (Object.hasOwn(value, "banned_construct_exceptions") && (!Array.isArray(value.banned_construct_exceptions)
      || value.banned_construct_exceptions.length !== 0)) refuse("manifest");
  if (!Array.isArray(value.capabilities) || value.capabilities.length !== 1) refuse("manifest");
  const row = fields(value.capabilities[0], ["category", "action", "target", "justification"], "manifest");
  if (row.category !== "fs" || row.action !== "read" || typeof row.target !== "string"
      || !/^[a-z][a-z0-9_-]{0,63}$/.test(row.target)) refuse("manifest");
  justification(row.justification);
  return Object.freeze({ packageName: value.package, resourceLabel: row.target, catalog,
    canonical: canonical(value), authorization: "not-evaluated", eligibility: "not-evaluated" });
}

Object.freeze(decodeOperationCatalog);
Object.freeze(admitReadRequirement);
