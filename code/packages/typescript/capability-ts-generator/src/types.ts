/**
 * # Generated types are partial DATA, not a sealed grant
 *
 * Emit one fixed, self-contained type surface. Only schema-admitted resource
 * labels enter property syntax. Caller prose stays in ASCII-escaped JSON
 * strings in single-line comments, so CR/LF/Unicode line separators and comment
 * markers cannot become directives or executable fragments. A real TypeScript
 * compile checks these properties; no emitted JavaScript is executed here.
 *
 * Canonical input correspondence does not bind the original raw source bytes
 * or authenticate the generator. The runtime guard and issuer remain absent.
 */
import { admitReadRequirement } from "./catalog.js";
import { copyGeneratedBytes } from "./bytes.js";
import { refuse } from "./errors.js";

export interface SnapshotTypeArtifacts {
  readonly kind: "types-only-data";
  readonly generatorFormat: "d21-snapshot-types-v1";
  readonly runtimeGuard: "unavailable";
  readonly authorization: "not-evaluated";
  readonly eligibility: "not-evaluated";
  readonly canonicalManifest: string;
  readonly canonicalCatalog: string;
  readonly artifact: Readonly<{ path: "src/capabilities.generated.ts"; content: string }>;
}

function commentData(value: string): string {
  return JSON.stringify(value).replace(/[^\x20-\x7e]/g,
    char => "\\u" + char.charCodeAt(0).toString(16).padStart(4, "0"));
}

/** Emit exactly one erased type file; no default provider or weak guard stub. */
export function emitSnapshotReadTypes(manifestBytes: Uint8Array, catalogBytes: Uint8Array): SnapshotTypeArtifacts {
  if (arguments.length !== 2) refuse("input");
  const required = admitReadRequirement(manifestBytes, catalogBytes);
  const content = [
    "// Generated partial types. Format: d21-snapshot-types-v1.",
    "// Runtime guard unavailable; authorization/eligibility not-evaluated.",
    "// Canonical manifest: " + commentData(required.canonical),
    "// Canonical catalog: " + commentData(required.catalog.canonical),
    "declare const snapshotReaderBrand: unique symbol;",
    'export type SnapshotReadErrorKind = "InvalidRequest" | "Denied" | "Closed" | "BudgetExceeded"',
    '  | "Busy" | "Interrupted" | "Io" | "Unsupported";',
    'export type SnapshotReadFailure = Readonly<{ kind: "error"; error: SnapshotReadErrorKind }>;',
    'export type SnapshotReadOutcome = Readonly<{ kind: "data"; bytes: Uint8Array; eof: boolean }> | SnapshotReadFailure;',
    'export type SnapshotCloseOutcome = Readonly<{ kind: "closed" }> | SnapshotReadFailure;',
    "export type SnapshotReader = Readonly<{",
    "  readonly [snapshotReaderBrand]: never;",
    "  read(requestedBytes: number): Promise<SnapshotReadOutcome>;",
    "  close(): Promise<SnapshotCloseOutcome>;",
    "}>;",
    "export type Capabilities = Readonly<{",
    "  readonly " + JSON.stringify(required.resourceLabel) + ": SnapshotReader;",
    "}>;",
    "",
  ].join("\n");
  // All characters are ASCII, so UTF-16 length equals encoded byte length.
  // The v1 admitted field bounds make this a defensive, unreachable ceiling;
  // tests exercise the real supplied-artifact byte cap without shrinking it.
  if (content.length > 65536) refuse("generated");
  return Object.freeze({
    kind: "types-only-data", generatorFormat: "d21-snapshot-types-v1", runtimeGuard: "unavailable",
    authorization: "not-evaluated", eligibility: "not-evaluated",
    canonicalManifest: required.canonical, canonicalCatalog: required.catalog.canonical,
    artifact: Object.freeze({ path: "src/capabilities.generated.ts", content }),
  });
}

/** Exact byte equality means only format correspondence; qualification remains unavailable. */
export function requireSnapshotReadTypes(manifestBytes: Uint8Array, catalogBytes: Uint8Array,
  actualGeneratedBytes: Uint8Array): SnapshotTypeArtifacts {
  if (arguments.length !== 3) refuse("input");
  const expected = emitSnapshotReadTypes(manifestBytes, catalogBytes);
  const actual = copyGeneratedBytes(actualGeneratedBytes);
  const content = expected.artifact.content;
  if (actual.length !== content.length) refuse("drift");
  for (let at = 0; at < actual.length; at++) {
    if (actual[at] !== content.charCodeAt(at)) refuse("drift");
  }
  return expected;
}

Object.freeze(emitSnapshotReadTypes);
Object.freeze(requireSnapshotReadTypes);
