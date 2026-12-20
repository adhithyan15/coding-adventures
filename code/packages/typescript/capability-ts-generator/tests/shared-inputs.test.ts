/** Explicit test boundary: read only these two fixed public repository inputs. */
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { decodeOperationCatalog, emitSnapshotReadTypes, requireSnapshotReadTypes } from "../src/index.js";
import { parseBytes, type Json } from "../src/json.js";

function object(value: Json): Record<string, Json> {
  assert.ok(value !== null && typeof value === "object" && !Array.isArray(value));
  return value;
}

test("actual shared catalog and strict schema constants correspond to the partial type emitter", () => {
  const catalogBytes = new Uint8Array(readFileSync(new URL("../../../../../specs/schemas/capability_operations.v1.json", import.meta.url)));
  const schemaBytes = new Uint8Array(readFileSync(new URL("../../../../../specs/schemas/capability_operations.schema.json", import.meta.url)));
  const catalog = decodeOperationCatalog(catalogBytes);
  const schema = object(parseBytes(schemaBytes));
  assert.equal(schema.$schema, "https://json-schema.org/draft/2020-12/schema");
  assert.equal(schema.additionalProperties, false);
  assert.deepEqual(schema.required, ["schema", "version", "profiles"]);
  const roots = object(schema.properties);
  assert.equal(object(roots.schema).const, "capability-operations-v1");
  assert.equal(object(roots.version).const, 1);
  const profile = object(object(roots.profiles).items);
  assert.equal(profile.additionalProperties, false);
  const props = object(profile.properties);
  assert.equal(object(props.id).const, catalog.profile);
  for (const [key, expected] of Object.entries({ category: "fs", action: "read",
    target_form: "single-resource-label-v1", semantics: "snapshot-sequential-reservation-v1" })) {
    assert.equal(object(props[key]).const, expected);
  }
  const methodSchema = object(props.methods);
  assert.deepEqual(methodSchema.prefixItems, [{ const: "read" }, { const: "close" }].map(row => Object.assign(Object.create(null), row)));
  assert.equal(methodSchema.items, false);
  assert.equal(methodSchema.minItems, 2); assert.equal(methodSchema.maxItems, 2);
  const ceilings = object(props.ceilings);
  assert.equal(ceilings.additionalProperties, false);
  const bounds = object(ceilings.properties);
  for (const [field, maximum, actual] of [
    ["read_bytes", 65536, catalog.ceilings.readBytes],
    ["reserved_bytes", 8388608, catalog.ceilings.reservedBytes],
    ["read_attempts", 4096, catalog.ceilings.readAttempts],
  ] as const) {
    const bound = object(bounds[field]);
    assert.equal(bound.type, "integer"); assert.equal(bound.minimum, 1); assert.equal(bound.maximum, maximum);
    assert.ok(actual >= 1 && actual <= maximum);
  }
  const manifest = new TextEncoder().encode(JSON.stringify({ version: 1, package: "rust/wasm-leb128-demo",
    capabilities: [{ category: "fs", action: "read", target: "input", justification: "Read one selected immutable snapshot." }],
    justification: "Separate demo consumer; this is requirement data only." }));
  const generated = emitSnapshotReadTypes(manifest, catalogBytes);
  assert.equal(generated.kind, "types-only-data");
  assert.equal(generated.authorization, "not-evaluated");
  assert.deepEqual(requireSnapshotReadTypes(manifest, catalogBytes, new TextEncoder().encode(generated.artifact.content)), generated);
});
