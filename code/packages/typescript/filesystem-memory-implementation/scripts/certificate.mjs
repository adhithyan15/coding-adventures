// The certificate is an artifact of completed checks. Node supplies coverage
// and conformance evidence, and the Rust harness rechecks the model proofs.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, realpathSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { run } from "node:test";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const certificatePath = join(root, "filesystem-memory-implementation.warrant.cert");
const embeddedPath = join(root, "src/certificate.ts");
const coverageFloor = 95;
const coverageFloorBp = coverageFloor * 100;
const cweSuites = {
  "CWE-22": ["cwe22_path_traversal", "closed-by-refinement-and-test"],
  "CWE-176": ["cwe176_null_and_separator", "closed-by-refinement-and-test"],
  "CWE-209": ["cwe209_fixed_error_messages", "closed-by-construction-and-test"],
  "CWE-400": ["cwe400_quota_conservation", "closed-by-refinement-and-test"],
  "CWE-1321": ["cwe1321_prototype_pollution", "closed-by-refinement-and-test"],
};
const read = (path) => readFileSync(join(root, path), "utf-8");
const packageDirs = ["../filesystem-contracts", "../filesystem-test-kit", "."];
const conformancePath = "tests/conformance.test.mjs";
const issuerPath = "scripts/certificate.mjs";
const canonicalContractPath = "../../../specs/contracts/filesystem/filesystem.warrant";

function declaredSources(config, excluded = []) {
  const { files } = JSON.parse(config);
  assert(files.every((name) => /^src\/[a-z0-9_-]+\.ts$/.test(name)), "unexpected package source path");
  const sources = [...files].sort().filter((name) => !excluded.includes(name));
  assert(sources.length > 0, "no declared package sources to seal");
  return sources;
}

function captureInputs() {
  const files = [
    canonicalContractPath, "../filesystem-contracts/contract.warrant", "../filesystem-test-kit/contract.warrant",
    "../tsconfig.base.json", "required_capabilities.json", conformancePath, issuerPath,
    "../../rust/Cargo.lock", "../../rust/constraint-vm/tests/ver39_filesystem_obligations.rs",
  ];
  for (const directory of packageDirs) {
    const excluded = directory === "." ? ["src/certificate.ts"] : [];
    const configPath = `${directory}/tsconfig.json`;
    files.push(configPath, `${directory}/package.json`, `${directory}/package-lock.json`);
    files.push(...declaredSources(read(configPath), excluded).map((name) => `${directory}/${name}`));
  }
  return Object.fromEntries(files.map((path) => [path, read(path)]));
}

const mode = process.argv[2];
assert(process.argv.length === 3 && ["--check", "--verify", "--issue"].includes(mode),
  "usage: certificate.mjs --check | --verify | --issue");
const inputs = captureInputs();
if (mode !== "--check") {
  // Use the same package build on freshly compiled sources for any end-to-end
  // verification or issuance. The ordinary BUILD already compiles before --check.
  const npm = process.env.npm_execpath;
  assert(npm, "use npm run check:certificate or npm run issue:certificate");
  for (const directory of packageDirs) {
    execFileSync(process.execPath, [npm, "run", "build"], { cwd: join(root, directory), stdio: "inherit" });
  }
}
assert.equal(
  realpathSync(fileURLToPath(import.meta.resolve("@coding-adventures/filesystem-contracts"))),
  realpathSync(join(root, "../filesystem-contracts/dist/index.js")),
  "issuer must use the sibling filesystem-contracts build",
);
assert.equal(
  realpathSync(join(root, "../filesystem-test-kit/node_modules/@coding-adventures/filesystem-contracts")),
  realpathSync(join(root, "../filesystem-contracts")),
  "test kit must use the sibling filesystem-contracts build",
);
const { FILESYSTEM_CONTRACT_PORTS, parseCertificate, sealCertificate, sha256Hex } =
  await import("@coding-adventures/filesystem-contracts");

async function implementationEvidence() {
  const prefix = "VER39_IMPLEMENTATION_EVIDENCE ";
  const evidence = [];
  let coverage;
  let summary;
  const tests = run({
    cwd: root,
    files: [join(root, conformancePath)],
    coverage: true,
    coverageIncludeGlobs: ["dist/memory_fs.js"],
    lineCoverage: coverageFloor,
    branchCoverage: coverageFloor,
  });
  for await (const { type, data } of tests) {
    if (type === "test:diagnostic" && data.message.startsWith(prefix)) {
      evidence.push(JSON.parse(data.message.slice(prefix.length)));
    } else if (type === "test:coverage") {
      const file = join(root, "dist/memory_fs.js");
      coverage = data.summary.files.find((entry) => resolve(root, entry.path) === file);
    } else if (type === "test:fail") {
      console.error(data.details.error);
    } else if (type === "test:summary") {
      summary = data;
    }
  }
  assert(summary?.success, "implementation evidence tests or coverage gate failed");
  assert(summary.counts.passed > 0, "no implementation evidence tests passed");
  for (const status of ["skipped", "cancelled", "todo"]) {
    assert.equal(summary.counts[status], 0, `implementation evidence tests marked ${status}`);
  }
  assert.equal(evidence.length, 1, "expected one completed implementation evidence report");
  const [report] = evidence;
  assert(report.passed && report.inLaneAlgebraicChecksPassed, "implementation evidence did not pass");
  assert(report.unitVectors >= 1 && report.pbtTrials >= 100 && report.fuzzBudget >= 64,
    "implementation evidence is below the VER39 minimum");
  assert(coverage?.totalLineCount > 0 && coverage.totalBranchCount > 0, "missing implementation coverage");
  const lineCoverageBp = Math.floor(coverage.coveredLineCount * 10_000 / coverage.totalLineCount);
  const branchCoverageBp = Math.floor(coverage.coveredBranchCount * 10_000 / coverage.totalBranchCount);
  assert(lineCoverageBp >= coverageFloorBp && branchCoverageBp >= coverageFloorBp, "coverage below floor");
  return { report, lineCoverageBp, branchCoverageBp };
}

function sourceEvidence() {
  const contract = inputs[canonicalContractPath];
  assert.equal(inputs["../filesystem-contracts/contract.warrant"], contract);
  assert.equal(inputs["../filesystem-test-kit/contract.warrant"], contract);
  const requiredCwes = [...contract.matchAll(/^--\| require_cwe (CWE-\d+) /gm)].map((row) => row[1]);
  const requiredProofs = [...contract.matchAll(/^--\| require_proof (\w+)$/gm)].map((row) => row[1]);
  assert(requiredCwes.length > 0 && requiredProofs.length > 0, "contract evidence requirements missing");
  assert.deepEqual(JSON.parse(inputs["required_capabilities.json"]).capabilities, [],
    "the in-memory implementation must declare no host grants");
  const portOps = Object.entries(FILESYSTEM_CONTRACT_PORTS)
    .flatMap(([port, ops]) => [...ops].map((operation) => `${port}.${operation}`))
    .sort();
  const sourceRecords = (directory, label, excluded) =>
    declaredSources(inputs[`${directory}/tsconfig.json`], excluded)
      .map((name) => [`${label}/${name}`, inputs[`${directory}/${name}`]]);
  const testKitInputs = [
    ...sourceRecords("../filesystem-contracts", "filesystem-contracts"),
    ...sourceRecords("../filesystem-test-kit", "filesystem-test-kit"),
    ...[conformancePath, issuerPath].map((name) => [`implementation/${name}`, inputs[name]]),
  ];
  return {
    requiredCwes,
    requiredProofs,
    portOps,
    digests: {
      contractSha256: sha256Hex(contract),
      surfaceSha256: sha256Hex(`${portOps.join("\n")}\n`),
      testKitSha256: sha256Hex(JSON.stringify(testKitInputs)),
      implementationSha256: sha256Hex(JSON.stringify(
        sourceRecords(".", "filesystem-memory-implementation", ["src/certificate.ts"]),
      )),
    },
  };
}

function checkedModelProofs() {
  const output = execFileSync("cargo", [
    "test", "--locked", "-p", "constraint-vm", "--test", "ver39_filesystem_obligations",
    "issue_ver39_model_evidence", "--", "--exact", "--ignored", "--nocapture",
  ], { cwd: join(root, "../../rust"), encoding: "utf-8" });
  const prefix = "VER39_CERT_PROOF ";
  return output.split("\n").filter((line) => line.startsWith(prefix)).map((line) => {
    const record = /^proof (\w+): unsat engine=([a-zA-Z0-9_.-]+) drat_verified=true program_sha256=([0-9a-f]{64}) proof_sha256=([0-9a-f]{64})$/.exec(line.slice(prefix.length));
    assert(record, "malformed Rust model evidence");
    const [, proofId, engine, programSha256, proofSha256] = record;
    return { proofId, engine, programSha256, proofSha256, dratVerified: true };
  });
}

function embeddedCertificate(certificateText, digests) {
  return [
    "// Generated by scripts/certificate.mjs --issue from checked evidence.",
    `export const MEMORY_FILESYSTEM_EXPECTED_DIGESTS = Object.freeze(${JSON.stringify(digests, null, 2)});`,
    "",
    `export const MEMORY_FILESYSTEM_CERTIFICATE: string = ${JSON.stringify(certificateText)};`,
    "",
  ].join("\n");
}

const { requiredCwes, requiredProofs, portOps, digests } = sourceEvidence();
const { report, lineCoverageBp, branchCoverageBp } = await implementationEvidence();
assert.deepEqual([...requiredCwes].sort(), Object.keys(cweSuites).sort());
assert.deepEqual([...requiredCwes].sort(), Object.keys(report.cweResults).sort());
const cwes = Object.entries(cweSuites).map(([cweId, [suite, disposition]]) => {
  const record = report.cweResults[cweId];
  assert(record.passed && record.vectors > 0, `missing passed vectors for ${cweId}`);
  return { cweId, suite, disposition, vectors: record.vectors };
});
const previousText = readFileSync(certificatePath, "utf-8");
let proofs;
if (mode === "--check") {
  // Cargo-independent package builds check the implementation claims. The
  // Rust package's integration test checks all sealed model records in CI.
  const current = parseCertificate(previousText);
  assert(current.ok, "committed certificate is malformed");
  proofs = Object.values(current.value.proofs);
} else {
  proofs = checkedModelProofs();
}
assert.deepEqual(proofs.map((row) => row.proofId), requiredProofs);
assert(proofs.every((row) => row.dratVerified), "missing checked model proof");
assert.deepEqual(captureInputs(), inputs, "certificate inputs changed while checking evidence");
const certificateText = sealCertificate({
  subject: "typescript/filesystem-memory-implementation",
  contractId: "filesystem",
  ...digests,
  portOps,
  bounds: [],
  unitVectorCount: report.unitVectors,
  pbtTrials: report.pbtTrials,
  pbtSeed: report.pbtSeed,
  fuzzCorpus: report.fuzzCorpus,
  fuzzBudget: report.fuzzBudget,
  lineCoverageBp,
  branchCoverageBp,
  lineFloorBp: coverageFloorBp,
  branchFloorBp: coverageFloorBp,
  cwes,
  proofs,
});
const parsed = parseCertificate(certificateText);
assert(parsed.ok, "generated certificate does not satisfy its wire format");
const embedded = embeddedCertificate(certificateText, {
  ...digests, certBodySha256: parsed.value.certBodySha256,
});
if (mode === "--issue") {
  const staging = mkdtempSync(join(root, ".certificate-"));
  try {
    const staged = join(staging, "warrant.cert");
    const stagedPin = join(staging, "certificate.ts");
    const previous = join(staging, "previous.cert");
    writeFileSync(staged, certificateText);
    writeFileSync(stagedPin, embedded);
    writeFileSync(previous, previousText);
    renameSync(staged, certificatePath);
    try {
      renameSync(stagedPin, embeddedPath);
    } catch (error) {
      renameSync(previous, certificatePath);
      throw error;
    }
  } finally {
    rmSync(staging, { recursive: true });
  }
} else {
  assert.equal(certificateText, previousText, "certificate differs from checked evidence");
  assert.equal(readFileSync(embeddedPath, "utf-8"), embedded, "runtime certificate pin differs");
}
console.log(`${mode === "--issue" ? "Issued" : "Checked"} warrant.cert ${parsed.value.certBodySha256}`);
console.log(`${report.unitVectors} unit checks, ${report.pbtTrials} property trials, ${report.fuzzBudget} fuzz trials, ${cwes.length} CWE suites, ${lineCoverageBp / 100}% line and ${branchCoverageBp / 100}% branch coverage`);
