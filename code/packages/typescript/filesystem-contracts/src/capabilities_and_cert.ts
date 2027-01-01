/**
 * Parsers, checkers, and sub-millisecond verifiers for:
 *   1. `warrant.capabilities` (`warrant <id> v2 profile capabilities`, VER39 §2)
 *   2. `warrant.cert` (`warrant-cert v1`, VER39 §3)
 *
 * Neither format uses JSON: both are line-oriented, deterministic ASCII formats
 * with bounded input sizes, comment support (`--` in `warrant.capabilities`),
 * and single-pass verification.
 */

import { type Result, err, ok } from "./errors.js";
import { sha256Hex, utf8ByteLength } from "./sha256.js";

/** Maximum byte size accepted for a `warrant.capabilities` or `warrant.cert` document. */
export const MAX_DOCUMENT_BYTES = 65_536;

/** Maximum line count accepted for a `warrant.cert` document. */
export const MAX_CERT_LINES = 512;

/** Package roles recognized by VER37 §2.1 and VER39 §2.2. */
export type PackageRole =
  | "contracts"
  | "test-kit"
  | "implementation"
  | "consumer"
  | "composition";

/** Justified implementation binding allowed only in `role: composition` (`W3901`, `W3902`). */
export interface ImplementationBinding {
  readonly implementationPackage: string;
  readonly contractId: string;
  readonly issue: number;
  readonly reason: string;
}

/** Narrowed partial-view declaration on a contract port (`W3903`, `W3905`). */
export interface PortViewDecl {
  readonly contractId: string;
  readonly viewName: string;
  readonly portName: string;
  readonly ops: readonly string[];
}

/** Delegated partial-view declaration from a composer to a consumer (`W3904`). */
export interface DelegatedViewDecl extends PortViewDecl {
  readonly targetConsumer: string;
}

/** Parsed and validated `warrant.capabilities` manifest. */
export interface CapabilitiesManifest {
  readonly warrantId: string;
  readonly packageId: string;
  readonly role: PackageRole;
  readonly hostGrants: readonly string[];
  readonly bindings: readonly ImplementationBinding[];
  readonly views: readonly PortViewDecl[];
  readonly delegations: readonly DelegatedViewDecl[];
}

/** Structured diagnostic returned by capability or certificate verification. */
export interface VerificationFailure {
  readonly code: string;
  readonly detail: string;
}

const VALID_ROLES: ReadonlySet<string> = new Set([
  "contracts",
  "test-kit",
  "implementation",
  "consumer",
  "composition",
]);

const PKG_ID_RE = /^[a-z0-9_]+\/[a-z0-9_-]+$/;
const IDENT_RE = /^[A-Za-z_][A-Za-z0-9_]*$/;
const HEX64_RE = /^[0-9a-f]{64}$/;
const NON_NEG_INT_RE = /^(?:0|[1-9][0-9]{0,8})$/;

function parseNonNegInt(raw: string | undefined): number | null {
  return raw !== undefined && NON_NEG_INT_RE.test(raw) ? Number(raw) : null;
}

function fail(code: string, detail: string): Result<never, VerificationFailure> {
  return err(Object.freeze({ code, detail }));
}

function stripComment(rawLine: string): string {
  const idx = rawLine.indexOf("--");
  return idx >= 0 ? rawLine.slice(0, idx) : rawLine;
}

/**
 * Parse and check a `warrant.capabilities` document (`VER39` §2.2–§2.3).
 *
 * `contractPorts` maps `<contractId>` -> `<portName>` -> `Set<opName>`.
 */
export function parseCapabilitiesManifest(
  source: string,
  contractPorts: Readonly<Record<string, Readonly<Record<string, ReadonlySet<string>>>>>,
): Result<CapabilitiesManifest, VerificationFailure> {
  if (typeof source !== "string" || source.length === 0 || source.length > MAX_DOCUMENT_BYTES) {
    return fail("VER39_CAP_SIZE", "capability manifest is empty or exceeds 64 KiB");
  }
  if (/[^\x00-\x7f]/.test(source)) {
    const byteLength = utf8ByteLength(source);
    if (byteLength < 0 || byteLength > MAX_DOCUMENT_BYTES) {
      return fail("VER39_CAP_SIZE", "capability manifest is invalid UTF-8 or exceeds 64 KiB");
    }
  }
  if (source.includes("\r") || source.includes("\t") || source.includes("\u0000")) {
    return fail("VER39_CAP_LAYOUT", "capability manifest forbids CR, tab, and NUL bytes");
  }

  const lines: Array<{ readonly indent: number; readonly text: string; readonly lineNo: number }> =
    [];
  const rawLines = source.split("\n");
  for (let i = 0; i < rawLines.length; i += 1) {
    const raw = rawLines[i];
    if (raw.endsWith(" ")) {
      return fail("VER39_CAP_LAYOUT", `line ${i + 1}: trailing spaces are refused`);
    }
    const clean = stripComment(raw).trimEnd();
    if (clean.trim().length === 0) continue;
    let indent = 0;
    while (indent < clean.length && clean[indent] === " ") indent += 1;
    if (indent % 2 !== 0) {
      return fail("VER39_CAP_LAYOUT", `line ${i + 1}: indentation must be a multiple of 2 spaces`);
    }
    lines.push({ indent, text: clean.slice(indent), lineNo: i + 1 });
  }

  if (lines.length < 4) {
    return fail("VER39_CAP_SYNTAX", "capability manifest is incomplete");
  }

  const header = lines[0];
  const headerMatch = /^warrant\s+([A-Za-z_][A-Za-z0-9_]*)\s+v2\s+profile\s+capabilities$/.exec(
    header.text,
  );
  if (header.indent !== 0 || headerMatch === null) {
    return fail(
      "VER39_CAP_HEADER",
      "line 1 must be `warrant <id> v2 profile capabilities` at indent 0",
    );
  }
  const warrantId = headerMatch[1];

  let packageId: string | undefined;
  let role: PackageRole | undefined;
  let hostGrants: string[] | undefined;
  const bindings: ImplementationBinding[] = [];
  const views: PortViewDecl[] = [];
  const delegations: DelegatedViewDecl[] = [];
  const seenViews = new Set<string>();

  let cursor = 1;
  while (cursor < lines.length) {
    const row = lines[cursor];
    if (row.indent !== 2) {
      return fail("VER39_CAP_INDENT", `line ${row.lineNo}: expected top-level clause at indent 2`);
    }

    if (row.text.startsWith("package:")) {
      const val = row.text.slice("package:".length).trim();
      if (packageId !== undefined || !PKG_ID_RE.test(val)) {
        return fail("VER39_CAP_PACKAGE", `line ${row.lineNo}: invalid or duplicate package id`);
      }
      packageId = val;
      cursor += 1;
    } else if (row.text.startsWith("role:")) {
      const val = row.text.slice("role:".length).trim();
      if (role !== undefined || !VALID_ROLES.has(val)) {
        return fail("VER39_CAP_ROLE", `line ${row.lineNo}: invalid or duplicate package role`);
      }
      role = val as PackageRole;
      cursor += 1;
    } else if (row.text.startsWith("host_grants:")) {
      const val = row.text.slice("host_grants:".length).trim();
      if (hostGrants !== undefined || val.length === 0) {
        return fail("VER39_CAP_GRANTS", `line ${row.lineNo}: empty or duplicate host_grants`);
      }
      if (val === "none") {
        hostGrants = [];
      } else {
        const parts = val
          .split(",")
          .map((s) => s.trim())
          .filter((s) => s.length > 0);
        if (parts.length === 0 || parts.includes("none")) {
          return fail("VER39_CAP_GRANTS", `line ${row.lineNo}: malformed host_grants list`);
        }
        hostGrants = parts;
      }
      cursor += 1;
    } else if (row.text.startsWith("bind implementation ")) {
      const implPkg = row.text.slice("bind implementation ".length).trim();
      if (!PKG_ID_RE.test(implPkg)) {
        return fail("VER39_CAP_BIND", `line ${row.lineNo}: invalid implementation package id`);
      }
      cursor += 1;
      let contractId = "";
      let issue = -1;
      let reason = "";
      while (cursor < lines.length && lines[cursor].indent === 4) {
        const sub = lines[cursor];
        if (sub.text.startsWith("implements:")) {
          contractId = sub.text.slice("implements:".length).trim();
        } else if (sub.text.startsWith("issue:")) {
          const parsed = parseNonNegInt(sub.text.slice("issue:".length).trim());
          issue = parsed ?? -1;
        } else if (sub.text.startsWith("reason:")) {
          reason = sub.text.slice("reason:".length).trim();
        } else {
          return fail("VER39_CAP_BIND", `line ${sub.lineNo}: unknown bind attribute`);
        }
        cursor += 1;
      }
      if (!IDENT_RE.test(contractId)) {
        return fail("VER39_CAP_BIND", "bind implementation requires valid `implements:` contract");
      }
      if (issue <= 0 || reason.length < 12) {
        return fail(
          "VER39_JUSTIFICATION_REQUIRED",
          "W3902: bind implementation requires positive integer `issue:` and `reason:` >= 12 chars",
        );
      }
      bindings.push(
        Object.freeze({
          implementationPackage: implPkg,
          contractId,
          issue,
          reason,
        }),
      );
    } else if (row.text.startsWith("use contract ")) {
      const contractId = row.text.slice("use contract ".length).trim();
      if (!IDENT_RE.test(contractId) || !Object.hasOwn(contractPorts, contractId)) {
        return fail("VER39_UNKNOWN_CONTRACT", `line ${row.lineNo}: unknown contract ${contractId}`);
      }
      const knownPorts = contractPorts[contractId];
      cursor += 1;
      while (cursor < lines.length && lines[cursor].indent === 4) {
        const vrow = lines[cursor];
        const viewMatch = /^view\s+([A-Za-z_][A-Za-z0-9_]*)\s+of\s+port\s+([A-Za-z_][A-Za-z0-9_]*)$/.exec(
          vrow.text,
        );
        const delMatch =
          /^delegate\s+view\s+([A-Za-z_][A-Za-z0-9_]*)\s+of\s+port\s+([A-Za-z_][A-Za-z0-9_]*)\s+to\s+([a-z0-9_]+\/[a-z0-9_-]+)$/.exec(
            vrow.text,
          );
        if (viewMatch === null && delMatch === null) {
          return fail("VER39_CAP_VIEW", `line ${vrow.lineNo}: malformed view declaration`);
        }
        cursor += 1;
        if (cursor >= lines.length || lines[cursor].indent !== 6 || !lines[cursor].text.startsWith("ops:")) {
          return fail("VER39_CAP_VIEW", `line ${vrow.lineNo}: view requires indented ops: row`);
        }
        const rawOps = lines[cursor].text
          .slice("ops:".length)
          .split(",")
          .map((s) => s.trim())
          .filter((s) => s.length > 0);
        cursor += 1;

        const viewName = viewMatch !== null ? viewMatch[1] : delMatch![1];
        const portName = viewMatch !== null ? viewMatch[2] : delMatch![2];
        if (!Object.hasOwn(knownPorts, portName)) {
          return fail("VER39_UNKNOWN_PORT", `line ${vrow.lineNo}: unknown port ${portName}`);
        }
        const portOps = knownPorts[portName];
        if (rawOps.length === 0) {
          return fail("VER39_EMPTY_VIEW", `W3903: view ${viewName} declares no operations`);
        }
        const seen = new Set<string>();
        for (const op of rawOps) {
          if (seen.has(op) || !portOps.has(op)) {
            return fail(
              "VER39_INVALID_VIEW_OP",
              `W3903: operation ${op} is invalid or duplicated on ${portName}`,
            );
          }
          seen.add(op);
        }

        if (viewMatch !== null) {
          const viewKey = `${contractId}:${viewName}`;
          if (seenViews.has(viewKey)) {
            return fail("VER39_DUPLICATE_VIEW", `duplicate view declaration ${viewName}`);
          }
          seenViews.add(viewKey);
          views.push(
            Object.freeze({
              contractId,
              viewName,
              portName,
              ops: Object.freeze([...rawOps]),
            }),
          );
        } else {
          delegations.push(
            Object.freeze({
              contractId,
              viewName,
              portName,
              targetConsumer: delMatch![3],
              ops: Object.freeze([...rawOps]),
            }),
          );
        }
      }
    } else {
      return fail("VER39_CAP_CLAUSE", `line ${row.lineNo}: unexpected clause`);
    }
  }

  if (packageId === undefined || role === undefined || hostGrants === undefined) {
    return fail("VER39_CAP_MISSING_FIELDS", "package, role, and host_grants rows are mandatory");
  }

  if (bindings.length > 0 && role !== "composition") {
    return fail(
      "VER39_NOT_A_COMPOSER",
      "W3901: only a `role: composition` package may declare `bind implementation`",
    );
  }
  if (delegations.length > 0 && role !== "composition") {
    return fail(
      "VER39_NOT_A_COMPOSER",
      "W3901: only a `role: composition` package may declare `delegate view`",
    );
  }

  return ok(
    Object.freeze({
      warrantId,
      packageId,
      role,
      hostGrants: Object.freeze(hostGrants),
      bindings: Object.freeze(bindings),
      views: Object.freeze(views),
      delegations: Object.freeze(delegations),
    }),
  );
}

/**
 * Check `W3904`: every `delegate view` in `composer` matches an exact `view`
 * in the target consumer's `CapabilitiesManifest` (preventing authority
 * widening or missing operations).
 */
export function verifyDelegations(
  composer: CapabilitiesManifest,
  consumers: Readonly<Record<string, CapabilitiesManifest>>,
): Result<true, VerificationFailure> {
  if (composer.role !== "composition") {
    return fail("VER39_NOT_A_COMPOSER", "verifyDelegations requires a composition manifest");
  }
  for (const del of composer.delegations) {
    const target = Object.hasOwn(consumers, del.targetConsumer)
      ? consumers[del.targetConsumer]
      : undefined;
    if (target === undefined || target.packageId !== del.targetConsumer) {
      return fail(
        "VER39_MISSING_CONSUMER_MANIFEST",
        `missing capability manifest for delegated consumer ${del.targetConsumer}`,
      );
    }
    const matching = target.views.find(
      (v) =>
        v.contractId === del.contractId &&
        v.viewName === del.viewName &&
        v.portName === del.portName,
    );
    if (matching === undefined) {
      return fail(
        "VER39_VIEW_MISMATCH",
        `W3904: consumer ${del.targetConsumer} does not declare view ${del.viewName}`,
      );
    }
    const delSorted = [...del.ops].sort().join(",");
    const conSorted = [...matching.ops].sort().join(",");
    if (delSorted !== conSorted) {
      return fail(
        "VER39_VIEW_MISMATCH",
        `W3904: delegated ops [${delSorted}] differ from consumer ops [${conSorted}]`,
      );
    }
  }
  return ok(true);
}

// ---------------------------------------------------------------------------
// Compositional Certificate (`warrant-cert v1`, VER39 §3)
// ---------------------------------------------------------------------------

/** Allowed closed CWE dispositions in `warrant-cert v1`. */
export type CweDisposition =
  | "closed-by-construction-and-test"
  | "closed-by-refinement-and-test"
  | "closed-by-proof-and-test";

const VALID_DISPOSITIONS: ReadonlySet<string> = new Set([
  "closed-by-construction-and-test",
  "closed-by-refinement-and-test",
  "closed-by-proof-and-test",
]);

/** CWE closure record inside `warrant.cert`. */
export interface CertificateCweRecord {
  readonly cweId: string;
  readonly disposition: CweDisposition;
  readonly suite: string;
  readonly vectors?: number;
  readonly proofId?: string;
}

/** Certified `constraint-vm` + `drat-check` UNSAT proof record inside `warrant.cert`. */
export interface CertificateProofRecord {
  readonly proofId: string;
  readonly engine: string;
  readonly dratVerified: boolean;
  readonly programSha256: string;
  readonly proofSha256: string;
}

/** Parsed `warrant-cert v1` compositional certificate. */
export interface CompositionalCertificate {
  readonly subject: string;
  readonly contractId: string;
  readonly contractSha256: string;
  readonly surfaceSha256: string;
  readonly testKitSha256: string;
  readonly implementationSha256: string;
  readonly initEffects: string;
  readonly portOps: readonly string[];
  readonly bounds: Readonly<Record<string, string>>;
  readonly unitVectorCount: number;
  readonly pbtTrials: number;
  readonly pbtSeed: string;
  readonly fuzzCorpus: number;
  readonly fuzzBudget: number;
  readonly lineCoverageBp: number;
  readonly lineFloorBp: number;
  readonly branchCoverageBp: number;
  readonly branchFloorBp: number;
  readonly cwes: Readonly<Record<string, CertificateCweRecord>>;
  readonly proofs: Readonly<Record<string, CertificateProofRecord>>;
  readonly certBodySha256: string;
}

/** Input fields used to seal a canonical `warrant-cert v1` ASCII artifact. */
export interface CertificateSealInput {
  readonly subject: string;
  readonly contractId: string;
  readonly contractSha256: string;
  readonly surfaceSha256: string;
  readonly testKitSha256: string;
  readonly implementationSha256: string;
  readonly portOps: readonly string[];
  readonly bounds: ReadonlyArray<readonly [string, string]>;
  readonly unitVectorCount: number;
  readonly pbtTrials: number;
  readonly pbtSeed: string;
  readonly fuzzCorpus: number;
  readonly fuzzBudget: number;
  readonly lineCoverageBp: number;
  readonly lineFloorBp: number;
  readonly branchCoverageBp: number;
  readonly branchFloorBp: number;
  readonly cwes: readonly CertificateCweRecord[];
  readonly proofs: readonly CertificateProofRecord[];
}

/** Deterministically serialize and seal a `warrant-cert v1` ASCII document. */
export function sealCertificate(input: CertificateSealInput): string {
  const sortedOps = [...input.portOps].sort().join(" ");
  const bodyLines: string[] = [
    "warrant-cert v1",
    `subject: ${input.subject}`,
    `contract_id: ${input.contractId}`,
    `contract_sha256: ${input.contractSha256}`,
    `surface_sha256: ${input.surfaceSha256}`,
    `test_kit_sha256: ${input.testKitSha256}`,
    `implementation_sha256: ${input.implementationSha256}`,
    "init_effects: none",
    `port_ops: ${sortedOps}`,
  ];
  for (const [op, spec] of input.bounds) {
    bodyLines.push(`bound ${op}: ${spec}`);
  }
  bodyLines.push(`evidence unit_vectors: pass count=${input.unitVectorCount}`);
  bodyLines.push(`evidence pbt_properties: pass trials=${input.pbtTrials} seed=${input.pbtSeed}`);
  bodyLines.push(
    `evidence coverage_fuzz: pass corpus=${input.fuzzCorpus} budget=${input.fuzzBudget}`,
  );
  bodyLines.push(
    `evidence line_coverage_bp: ${input.lineCoverageBp} floor_bp=${input.lineFloorBp}`,
  );
  bodyLines.push(
    `evidence branch_coverage_bp: ${input.branchCoverageBp} floor_bp=${input.branchFloorBp}`,
  );
  for (const cwe of input.cwes) {
    const vecPart = cwe.vectors !== undefined ? ` vectors=${cwe.vectors}` : "";
    const proofPart = cwe.proofId !== undefined ? ` proof=${cwe.proofId}` : "";
    bodyLines.push(`cwe ${cwe.cweId}: ${cwe.disposition} suite=${cwe.suite}${vecPart}${proofPart}`);
  }
  for (const pf of input.proofs) {
    bodyLines.push(
      `proof ${pf.proofId}: unsat engine=${pf.engine} drat_verified=${pf.dratVerified} program_sha256=${pf.programSha256} proof_sha256=${pf.proofSha256}`,
    );
  }
  const bodyText = `${bodyLines.join("\n")}\n`;
  const digest = sha256Hex(bodyText);
  return `${bodyText}cert_body_sha256: ${digest}\nend warrant-cert\n`;
}

/** Parse and check the framing and body hash of a `warrant-cert v1` document. */
export function parseCertificate(
  source: string,
): Result<CompositionalCertificate, VerificationFailure> {
  if (typeof source !== "string" || source.length === 0 || source.length > MAX_DOCUMENT_BYTES) {
    return fail("VER39_CERT_SIZE", "certificate is empty or exceeds 64 KiB");
  }
  if (/[^\x20-\x7e\n]/.test(source)) {
    return fail("VER39_CERT_ASCII", "certificate must contain printable ASCII and LF only");
  }
  const trimmed = source.endsWith("\n") ? source.slice(0, -1) : source;
  const lines = trimmed.split("\n");
  if (lines.length < 15 || lines.length > MAX_CERT_LINES) {
    return fail("VER39_CERT_FRAMING", "certificate line count out of valid range");
  }
  if (lines[0] !== "warrant-cert v1" || lines[lines.length - 1] !== "end warrant-cert") {
    return fail("VER39_CERT_FRAMING", "missing `warrant-cert v1` header or `end warrant-cert` trailer");
  }
  const digestLine = lines[lines.length - 2];
  if (!digestLine.startsWith("cert_body_sha256: ")) {
    return fail("VER39_CERT_FRAMING", "missing `cert_body_sha256:` before `end warrant-cert`");
  }
  const claimedDigest = digestLine.slice("cert_body_sha256: ".length);
  if (!HEX64_RE.test(claimedDigest)) {
    return fail("VER39_CERT_TAMPERED", "malformed cert_body_sha256 hex digest");
  }
  // Framing and ASCII checks make each body code unit exactly one byte.
  // Count back from the trailer to keep the LF immediately before the digest.
  const bodyLength = trimmed.length - digestLine.length - "end warrant-cert".length - 1;
  const bodyBytes = new Uint8Array(bodyLength);
  for (let i = 0; i < bodyLength; i += 1) {
    bodyBytes[i] = source.charCodeAt(i);
  }
  const actualDigest = sha256Hex(bodyBytes);
  if (actualDigest !== claimedDigest) {
    return fail("VER39_CERT_TAMPERED", "cert_body_sha256 does not match certificate body");
  }

  const scalars = new Map<string, string>();
  const bounds = Object.create(null) as Record<string, string>;
  const evidence = new Map<string, string>();
  const cwes = Object.create(null) as Record<string, CertificateCweRecord>;
  const proofs = Object.create(null) as Record<string, CertificateProofRecord>;

  for (let i = 1; i < lines.length - 2; i += 1) {
    const line = lines[i];
    const colon = line.indexOf(": ");
    if (colon <= 0) {
      return fail("VER39_CERT_SYNTAX", `line ${i + 1}: missing ': ' delimiter`);
    }
    const head = line.slice(0, colon);
    const val = line.slice(colon + 2);
    if (head.startsWith("bound ")) {
      const boundOp = head.slice("bound ".length);
      if (Object.hasOwn(bounds, boundOp)) {
        return fail("VER39_CERT_SYNTAX", `duplicate bound key ${boundOp}`);
      }
      bounds[boundOp] = val;
    } else if (head.startsWith("evidence ")) {
      const evKey = head.slice("evidence ".length);
      if (evidence.has(evKey)) {
        return fail("VER39_CERT_SYNTAX", `duplicate evidence key ${evKey}`);
      }
      evidence.set(evKey, val);
    } else if (head.startsWith("cwe ")) {
      const cweId = head.slice("cwe ".length);
      if (Object.hasOwn(cwes, cweId)) {
        return fail("VER39_CERT_SYNTAX", `duplicate cwe record ${cweId}`);
      }
      const tokens = val.split(" ");
      const disp = tokens[0];
      if (!VALID_DISPOSITIONS.has(disp)) {
        return fail("VER39_UNCLOSED_CWE", `invalid or unclosed CWE disposition '${disp}' on ${cweId}`);
      }
      const kv = parseKvTokens(tokens.slice(1));
      const suite = kv["suite"];
      if (!suite) return fail("VER39_CERT_SYNTAX", `cwe ${cweId} missing suite=`);
      let vectors: number | undefined;
      if (kv["vectors"] !== undefined) {
        const parsedVectors = parseNonNegInt(kv["vectors"]);
        if (parsedVectors === null || parsedVectors < 1) {
          return fail("VER39_CERT_SYNTAX", `cwe ${cweId} carries invalid vectors count`);
        }
        vectors = parsedVectors;
      }
      cwes[cweId] = Object.freeze({
        cweId,
        disposition: disp as CweDisposition,
        suite,
        ...(vectors !== undefined ? { vectors } : {}),
        ...(kv["proof"] !== undefined ? { proofId: kv["proof"] } : {}),
      });
    } else if (head.startsWith("proof ")) {
      const proofId = head.slice("proof ".length);
      if (Object.hasOwn(proofs, proofId)) {
        return fail("VER39_CERT_SYNTAX", `duplicate proof record ${proofId}`);
      }
      const tokens = val.split(" ");
      if (tokens[0] !== "unsat") {
        return fail("VER39_INVALID_PROOF", `proof ${proofId} status must be unsat`);
      }
      const kv = parseKvTokens(tokens.slice(1));
      const progSha = kv["program_sha256"] ?? "";
      const pfSha = kv["proof_sha256"] ?? "";
      if (!HEX64_RE.test(progSha) || !HEX64_RE.test(pfSha) || !kv["engine"]) {
        return fail("VER39_INVALID_PROOF", `proof ${proofId} missing valid sha256 or engine`);
      }
      proofs[proofId] = Object.freeze({
        proofId,
        engine: kv["engine"],
        dratVerified: kv["drat_verified"] === "true",
        programSha256: progSha,
        proofSha256: pfSha,
      });
    } else {
      if (scalars.has(head)) {
        return fail("VER39_CERT_SYNTAX", `duplicate scalar key ${head}`);
      }
      scalars.set(head, val);
    }
  }

  const subject = scalars.get("subject") ?? "";
  const contractId = scalars.get("contract_id") ?? "";
  const contractSha256 = scalars.get("contract_sha256") ?? "";
  const surfaceSha256 = scalars.get("surface_sha256") ?? "";
  const testKitSha256 = scalars.get("test_kit_sha256") ?? "";
  const implementationSha256 = scalars.get("implementation_sha256") ?? "";
  const initEffects = scalars.get("init_effects") ?? "";
  const portOpsRaw = scalars.get("port_ops") ?? "";

  if (
    !PKG_ID_RE.test(subject) ||
    !IDENT_RE.test(contractId) ||
    !HEX64_RE.test(contractSha256) ||
    !HEX64_RE.test(surfaceSha256) ||
    !HEX64_RE.test(testKitSha256) ||
    !HEX64_RE.test(implementationSha256) ||
    portOpsRaw.length === 0
  ) {
    return fail("VER39_CERT_FIELDS", "certificate is missing required identity or sha256 fields");
  }

  const unitEv = parsePassKv(evidence.get("unit_vectors"));
  const pbtEv = parsePassKv(evidence.get("pbt_properties"));
  const fuzzEv = parsePassKv(evidence.get("coverage_fuzz"));
  const lineEv = parseBpRow(evidence.get("line_coverage_bp"));
  const branchEv = parseBpRow(evidence.get("branch_coverage_bp"));
  const unitVectorCount = parseNonNegInt(unitEv?.["count"]);
  const pbtTrials = parseNonNegInt(pbtEv?.["trials"]);
  const pbtSeed = pbtEv?.["seed"] ?? "";
  const fuzzCorpus = parseNonNegInt(fuzzEv?.["corpus"]);
  const fuzzBudget = parseNonNegInt(fuzzEv?.["budget"]);
  if (
    unitVectorCount === null ||
    pbtTrials === null ||
    pbtSeed.length === 0 ||
    fuzzCorpus === null ||
    fuzzBudget === null ||
    !lineEv ||
    !branchEv
  ) {
    return fail("VER39_EVIDENCE_INCOMPLETE", "missing or failed unit/pbt/fuzz/coverage evidence rows");
  }

  return ok(
    Object.freeze({
      subject,
      contractId,
      contractSha256,
      surfaceSha256,
      testKitSha256,
      implementationSha256,
      initEffects,
      portOps: Object.freeze(portOpsRaw.split(" ")),
      bounds: Object.freeze(bounds),
      unitVectorCount,
      pbtTrials,
      pbtSeed,
      fuzzCorpus,
      fuzzBudget,
      lineCoverageBp: lineEv.actual,
      lineFloorBp: lineEv.floor,
      branchCoverageBp: branchEv.actual,
      branchFloorBp: branchEv.floor,
      cwes: Object.freeze(cwes),
      proofs: Object.freeze(proofs),
      certBodySha256: claimedDigest,
    }),
  );
}

function parseKvTokens(tokens: readonly string[]): Record<string, string> {
  const out = Object.create(null) as Record<string, string>;
  for (const tok of tokens) {
    const eq = tok.indexOf("=");
    if (eq > 0) {
      out[tok.slice(0, eq)] = tok.slice(eq + 1);
    }
  }
  return out;
}

function parsePassKv(raw: string | undefined): Record<string, string> | null {
  if (raw === undefined) return null;
  const tokens = raw.split(" ");
  if (tokens[0] !== "pass") return null;
  return parseKvTokens(tokens.slice(1));
}

function parseBpRow(raw: string | undefined): { actual: number; floor: number } | null {
  if (raw === undefined) return null;
  const tokens = raw.split(" ");
  const actual = parseNonNegInt(tokens[0]);
  const kv = parseKvTokens(tokens.slice(1));
  const floor = parseNonNegInt(kv["floor_bp"]);
  if (actual === null || floor === null || actual > 10_000 || floor > 10_000) return null;
  return { actual, floor };
}

/** Expected digests and contract requirements passed to `verifyCertificate`. */
export interface VerifyCertificateOptions {
  readonly expectedContractId: string;
  /** Pin from an audited artifact, required when callers can replace certificate text. */
  readonly expectedCertBodySha256?: string;
  readonly expectedDigests: {
    readonly contractSha256: string;
    readonly surfaceSha256: string;
    readonly testKitSha256: string;
    readonly implementationSha256: string;
  };
  readonly requiredCwes: readonly string[];
  readonly requiredProofs: readonly string[];
  readonly composerManifest: CapabilitiesManifest;
  readonly consumerManifests: Readonly<Record<string, CapabilitiesManifest>>;
}

// Retain only the most recent successful parse. Its contents are frozen and
// the key is the exact certificate text, so the parser and digest checks can
// be reused without caching a verdict tied to a caller's verification policy.
let cachedCertificate:
  | { readonly text: string; readonly parsed: CompositionalCertificate }
  | undefined;

/**
 * Execute the full `< 1 ms` `VER39` §3.2 compositional certificate check at a
 * `*-composition` boundary without re-running implementation tests or SMT solving.
 */
export function verifyCertificate(
  certText: string,
  options: VerifyCertificateOptions,
): Result<CompositionalCertificate, VerificationFailure> {
  if (cachedCertificate === undefined || cachedCertificate.text !== certText) {
    const parsed = parseCertificate(certText);
    if (!parsed.ok) return parsed;
    cachedCertificate = { text: certText, parsed: parsed.value };
  }
  const cert = cachedCertificate.parsed;

  if (options.composerManifest.role !== "composition") {
    return fail("VER39_NOT_A_COMPOSER", "certificate verifier caller must have role: composition");
  }

  const bound = options.composerManifest.bindings.find(
    (b) =>
      b.implementationPackage === cert.subject && b.contractId === options.expectedContractId,
  );
  if (bound === undefined || cert.contractId !== options.expectedContractId) {
    return fail(
      "VER39_UNBOUND_IMPLEMENTATION",
      `certificate subject ${cert.subject} is not bound in composer manifest`,
    );
  }

  if (
    cert.contractSha256 !== options.expectedDigests.contractSha256 ||
    cert.surfaceSha256 !== options.expectedDigests.surfaceSha256 ||
    cert.testKitSha256 !== options.expectedDigests.testKitSha256 ||
    cert.implementationSha256 !== options.expectedDigests.implementationSha256
  ) {
    return fail(
      "VER39_DIGEST_DRIFT",
      "certificate contract, surface, test-kit, or implementation sha256 drifted",
    );
  }

  if (cert.initEffects !== "none") {
    return fail("VER39_IMPURE_INIT", "certificate init_effects must be `none`");
  }

  // Verify view operation coverage and consumer delegation match (`W3904`).
  const delCheck = verifyDelegations(options.composerManifest, options.consumerManifests);
  if (!delCheck.ok) return delCheck;

  const certOpSet = new Set(cert.portOps);
  for (const view of [...options.composerManifest.views, ...options.composerManifest.delegations]) {
    if (view.contractId !== cert.contractId) continue;
    for (const op of view.ops) {
      const qualified = `${view.portName}.${op}`;
      if (!certOpSet.has(qualified)) {
        return fail(
          "VER39_MISSING_PORT_OP",
          `certificate does not cover required view operation ${qualified}`,
        );
      }
    }
  }

  // Evidence ladder & 95% line/branch coverage floors.
  if (
    cert.unitVectorCount < 1 ||
    cert.pbtTrials < 100 ||
    cert.fuzzBudget < 64 ||
    cert.lineFloorBp < 9500 ||
    cert.branchFloorBp < 9500 ||
    cert.lineCoverageBp < cert.lineFloorBp ||
    cert.branchCoverageBp < cert.branchFloorBp
  ) {
    return fail(
      "VER39_LADDER_BELOW_FLOOR",
      "certificate evidence or line/branch coverage is below the 95% VER39 floor",
    );
  }

  // Required CWE closures and proof cross-links.
  for (const reqCwe of options.requiredCwes) {
    const row = Object.hasOwn(cert.cwes, reqCwe) ? cert.cwes[reqCwe] : undefined;
    if (row === undefined) {
      return fail("VER39_UNCLOSED_CWE", `missing required CWE closure record for ${reqCwe}`);
    }
    if (row.disposition === "closed-by-proof-and-test") {
      const linked =
        row.proofId !== undefined && Object.hasOwn(cert.proofs, row.proofId)
          ? cert.proofs[row.proofId]
          : undefined;
      if (linked === undefined || !linked.dratVerified) {
        return fail(
          "VER39_MISSING_CWE_PROOF",
          `CWE ${reqCwe} claims closed-by-proof-and-test without a verified proof record`,
        );
      }
    }
  }

  for (const reqProof of options.requiredProofs) {
    const pf = Object.hasOwn(cert.proofs, reqProof) ? cert.proofs[reqProof] : undefined;
    if (pf === undefined || !pf.dratVerified) {
      return fail(
        "VER39_UNVERIFIED_PROOF",
        `missing or non-DRAT-verified constraint-vm proof ${reqProof}`,
      );
    }
  }

  if (
    options.expectedCertBodySha256 !== undefined &&
    cert.certBodySha256 !== options.expectedCertBodySha256
  ) {
    return fail("VER39_CERT_EVIDENCE_DRIFT", "certificate body differs from the audited artifact");
  }
  return ok(cert);
}
